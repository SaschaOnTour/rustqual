pub(crate) mod classify;
mod fixed_value;
mod nested;
pub mod types;
pub(crate) mod visitor;

pub use classify::classify_function;
use syn::{File, ImplItem, Item, ItemFn, TraitItem};
pub use types::*;

use crate::adapters::shared::cfg_test::is_test_scope;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

use classify::extract_type_name;

/// Extract simple type names from function parameters for receiver type resolution.
/// Operation: iteration + pattern matching on type AST, no own calls.
fn extract_param_types(sig: &syn::Signature) -> std::collections::HashMap<String, String> {
    sig.inputs
        .iter()
        .filter_map(|arg| {
            if let syn::FnArg::Typed(pt) = arg {
                let name = if let syn::Pat::Ident(pi) = &*pt.pat {
                    pi.ident.to_string()
                } else {
                    return None;
                };
                extract_simple_type(&pt.ty).map(|t| (name, t))
            } else {
                None
            }
        })
        .collect()
}

/// Extract the simple type name from a type, unwrapping references and mutability.
/// Operation: recursive pattern matching, no own calls.
fn extract_simple_type(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(r) => extract_simple_type(&r.elem),
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// Count non-self parameters in a function signature.
/// Operation: simple iteration + filtering logic.
fn count_non_self_params(sig: &syn::Signature) -> usize {
    sig.inputs
        .iter()
        .filter(|arg| matches!(arg, syn::FnArg::Typed(_)))
        .count()
}

/// Raw inputs for assembling a `FunctionAnalysis`. Groups the seven fields that
/// map 1:1 into the record so the factory takes one cohesive value instead of a
/// long parameter list.
struct FunctionParts {
    name: String,
    file: String,
    line: usize,
    column: usize,
    classification: Classification,
    parent_type: Option<String>,
    complexity: Option<ComplexityMetrics>,
    own_calls: Vec<String>,
}

/// Construct a FunctionAnalysis with pre-computed qualified_name and severity.
/// Operation: string formatting + severity computation logic, no own calls.
fn build_function_analysis(parts: FunctionParts) -> FunctionAnalysis {
    let FunctionParts {
        name,
        file,
        line,
        column,
        classification,
        parent_type,
        complexity,
        own_calls,
    } = parts;
    let qualified_name = parent_type
        .as_ref()
        .map(|parent| format!("{parent}::{name}"))
        .unwrap_or_else(|| name.clone());
    let severity_of = |c: &Classification| compute_severity(c);
    let severity = severity_of(&classification);
    let effort_score = if let Classification::Violation {
        logic_locations,
        call_locations,
        ..
    } = &classification
    {
        let nesting = complexity.as_ref().map_or(0, |c| c.max_nesting);
        Some(
            logic_locations.len() as f64 * EFFORT_LOGIC_WEIGHT
                + call_locations.len() as f64 * EFFORT_CALL_WEIGHT
                + nesting as f64 * EFFORT_NESTING_WEIGHT,
        )
    } else {
        None
    };
    FunctionAnalysis {
        enclosing: None,
        has_receiver: false,
        name,
        file,
        line,
        column,
        classification,
        parent_type,
        iosp_suppressed: false,
        complexity,
        qualified_name,
        severity,
        cognitive_warning: false,
        cyclomatic_warning: false,
        magic_number_warning: false,
        nesting_depth_warning: false,
        function_length_warning: false,
        unsafe_warning: false,
        error_handling_warning: false,
        own_calls,
        parameter_count: 0,
        is_trait_impl: false,
        is_test: false,
        effort_score,
    }
}

/// Top-level file analyzer.
pub struct Analyzer<'a> {
    config: &'a Config,
    scope: &'a ProjectScope,
    cfg_test_files: Option<&'a std::collections::HashSet<String>>,
}

impl<'a> Analyzer<'a> {
    pub fn new(config: &'a Config, scope: &'a ProjectScope) -> Self {
        Self {
            config,
            scope,
            cfg_test_files: None,
        }
    }

    /// Attach the set of cfg-test-reachable file paths. Functions in files
    /// listed here start analysis with `in_test = true`, so helper
    /// functions inside companion test files (not annotated `#[test]`
    /// directly) are still recognised as test code.
    pub fn with_cfg_test_files(
        mut self,
        cfg_test_files: &'a std::collections::HashSet<String>,
    ) -> Self {
        self.cfg_test_files = Some(cfg_test_files);
        self
    }

    /// Analyze all functions in a parsed syn::File, those declared inside a
    /// function's body too: each is a function of its own.
    /// Trivial: iterator chain with logic in closures (lenient).
    pub fn analyze_file(&self, file: &File, file_path: &str) -> Vec<FunctionAnalysis> {
        let file_in_test = self.cfg_test_files.is_some_and(|s| s.contains(file_path));
        let nested = nested::items_in_blocks(file, file_in_test);
        let in_blocks = nested.into_iter().flat_map(|found| {
            let items = std::slice::from_ref(found.item);
            let analysed = self.analyze_items(items, file_path, found.in_test);
            analysed.into_iter().map(move |mut fa| {
                let path = found.modules.iter().map(String::as_str);
                fa.qualified_name = path
                    .chain([fa.qualified_name.as_str()])
                    .collect::<Vec<_>>()
                    .join("::");
                fa.enclosing = Some(found.owner.clone());
                fa
            })
        });
        let mut all = self.analyze_items(&file.items, file_path, file_in_test);
        all.extend(in_blocks);
        all
    }

    /// Analyze the functions among the items of a file or an inline module.
    /// Trivial: iterator chain.
    fn analyze_items(
        &self,
        items: &[Item],
        file_path: &str,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let is_test = |attrs: &[syn::Attribute]| in_test || is_test_scope(attrs, false);
        items
            .iter()
            .flat_map(|item| match item {
                Item::Fn(f) => vec![self.analyze_item_fn(f, file_path, None, in_test)],
                Item::Impl(i) => self.analyze_impl(i, file_path, is_test(&i.attrs)),
                Item::Trait(t) => self.analyze_trait(t, file_path, is_test(&t.attrs)),
                Item::Mod(m) => self.analyze_mod(m, file_path, is_test(&m.attrs)),
                _ => vec![],
            })
            .collect()
    }

    /// Build a FunctionAnalysis from classification results.
    /// Integration: orchestrates classify_function, compute_severity, build_function_analysis.
    fn classify_and_build(
        &self,
        name: String,
        file_path: &str,
        body: &syn::Block,
        parent_type: Option<String>,
        sig: &syn::Signature,
    ) -> FunctionAnalysis {
        // Only a type a path names has methods the scope knows by it; for
        // `<dyn T>` the receiver stays unresolved, as it was.
        let resolvable = parent_type.as_deref().filter(|t| !t.starts_with('<'));
        let type_ctx = (resolvable, sig);
        let (classification, complexity, own_calls) =
            classify_function(body, self.config, self.scope, &name, type_ctx);
        let start = sig.ident.span().start();
        build_function_analysis(FunctionParts {
            name,
            file: file_path.to_string(),
            line: start.line,
            column: start.column,
            classification,
            parent_type,
            complexity,
            own_calls,
        })
    }

    /// Analyze a single function item.
    /// Integration: orchestrates classify_and_build + test-flag resolution.
    fn analyze_item_fn(
        &self,
        item_fn: &ItemFn,
        file_path: &str,
        parent_type: Option<String>,
        in_test: bool,
    ) -> FunctionAnalysis {
        let name = item_fn.sig.ident.to_string();
        let mut fa =
            self.classify_and_build(name, file_path, &item_fn.block, parent_type, &item_fn.sig);
        fa.parameter_count = count_non_self_params(&item_fn.sig);
        fa.has_receiver = item_fn.sig.receiver().is_some();
        fa.is_test = in_test || is_test_scope(&item_fn.attrs, true);
        fa
    }

    /// Analyze all methods in an impl block.
    /// Integration: orchestrates extract_type_name + per-method analysis in iterator chain.
    fn analyze_impl(
        &self,
        item_impl: &syn::ItemImpl,
        file_path: &str,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let type_name = extract_type_name(item_impl);
        let trait_impl = item_impl.trait_.is_some();
        item_impl
            .items
            .iter()
            .filter_map(|impl_item| {
                if let ImplItem::Fn(method) = impl_item {
                    let name = method.sig.ident.to_string();
                    let mut fa = self.classify_and_build(
                        name,
                        file_path,
                        &method.block,
                        type_name.clone(),
                        &with_outer_consts(&method.sig, &item_impl.generics),
                    );
                    fa.parameter_count = count_non_self_params(&method.sig);
                    fa.has_receiver = method.sig.receiver().is_some();
                    fa.is_trait_impl = trait_impl;
                    fa.is_test = in_test || is_test_scope(&method.attrs, true);
                    Some(fa)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Analyze default method implementations in a trait.
    /// Trivial: iterator chain.
    fn analyze_trait(
        &self,
        item_trait: &syn::ItemTrait,
        file_path: &str,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let trait_name = item_trait.ident.to_string();
        item_trait
            .items
            .iter()
            .filter_map(|trait_item| {
                if let TraitItem::Fn(method) = trait_item {
                    let block = method.default.as_ref()?;
                    let name = method.sig.ident.to_string();
                    let mut fa = self.classify_and_build(
                        name,
                        file_path,
                        block,
                        Some(trait_name.clone()),
                        &with_outer_consts(&method.sig, &item_trait.generics),
                    );
                    fa.parameter_count = count_non_self_params(&method.sig);
                    fa.has_receiver = method.sig.receiver().is_some();
                    fa.is_trait_impl = true;
                    fa.is_test = in_test || is_test_scope(&method.attrs, true);
                    Some(fa)
                } else {
                    None
                }
            })
            .collect()
    }

    /// Recursively analyze inline modules. A function in one is named with
    /// the module (`a::go`), as the other checks name it: two `go` in two
    /// modules are two functions.
    /// Trivial: iterator chain.
    fn analyze_mod(
        &self,
        item_mod: &syn::ItemMod,
        file_path: &str,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let module = item_mod.ident.to_string();
        let items = item_mod.content.iter();
        items
            .flat_map(|(_, items)| self.analyze_items(items, file_path, in_test))
            .map(|mut fa| {
                fa.qualified_name = format!("{module}::{}", fa.qualified_name);
                fa
            })
            .collect()
    }
}

/// `signature` with the `const` generics of the `impl` or trait around it: a value
/// that one binds is as little fixed as one of the function's own.
/// Operation: clone and extend, no own calls.
fn with_outer_consts(signature: &syn::Signature, outer: &syn::Generics) -> syn::Signature {
    let mut signature = signature.clone();
    let consts = outer.const_params().cloned().map(syn::GenericParam::Const);
    signature.generics.params.extend(consts);
    signature
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
