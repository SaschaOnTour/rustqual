pub(crate) mod classify;
mod fixed_value;
mod function_parts;
pub(crate) mod import_paths;
pub(crate) mod local_items;
pub(crate) mod local_targets;
mod nested;
pub(crate) mod trait_impls;
pub mod types;
pub(crate) mod value_bindings;
pub(crate) mod visitor;

pub use classify::classify_function;
use syn::ext::IdentExt;
use syn::{File, ImplItem, Item, ItemFn, TraitItem};
pub use types::*;

use crate::adapters::shared::cfg_test::is_test_scope;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

use classify::extract_type_name;
use function_parts::{build_function_analysis, count_non_self_params, FunctionParts};
use import_paths::trait_as_imported;
use local_items::{declared_among, imported_among, LocalFn};

/// The file a function is in, and the functions the blocks around it declare.
type Where<'a> = (&'a str, &'a [Vec<LocalFn>]);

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
            let at = (file_path, found.visible.as_slice());
            let analysed = self.analyze_items(items, at, found.in_test, true);
            analysed.into_iter().map(move |mut fa| {
                let path = found.modules.iter().map(String::as_str);
                fa.qualified_name = path
                    .chain([fa.qualified_name.as_str()])
                    .collect::<Vec<_>>()
                    .join("::");
                fa.enclosing = found.owner.clone();
                fa
            })
        });
        let imports = [imported_among(&file.items)];
        let mut all = self.analyze_items(&file.items, (file_path, &imports), file_in_test, false);
        all.extend(in_blocks);
        all
    }

    /// Analyze the functions among the items of a file or an inline module.
    /// `outer` are the functions the blocks around the items declare: a
    /// module sees none of them.
    /// Trivial: iterator chain.
    fn analyze_items(
        &self,
        items: &[Item],
        at: Where<'_>,
        in_test: bool,
        in_body: bool,
    ) -> Vec<FunctionAnalysis> {
        let is_test = |attrs: &[syn::Attribute]| in_test || is_test_scope(attrs, false);
        let file_path = at.0;
        items
            .iter()
            .flat_map(|item| match item {
                Item::Fn(f) => vec![self.analyze_item_fn(f, at, None, in_test)],
                Item::Impl(i) => self.analyze_impl(i, at, is_test(&i.attrs)),
                Item::Trait(t) => self.analyze_trait(t, at, is_test(&t.attrs)),
                Item::Mod(m) => self.analyze_mod(m, file_path, is_test(&m.attrs), in_body),
                _ => vec![],
            })
            .collect()
    }

    /// Build a FunctionAnalysis from classification results.
    /// Integration: orchestrates classify_function, compute_severity, build_function_analysis.
    fn classify_and_build(
        &self,
        name: String,
        (file_path, outer): Where<'_>,
        body: &syn::Block,
        parent_type: Option<String>,
        sig: &syn::Signature,
    ) -> FunctionAnalysis {
        // Only a type a path names has methods the scope knows by it; for
        // `<dyn T>` the receiver stays unresolved, as it was.
        let resolvable = parent_type.as_deref().filter(|t| !t.starts_with('<'));
        let declared = classify::Declared {
            name: &name,
            parent_type: resolvable,
            sig,
            outer,
        };
        let (classification, complexity, own_calls) =
            classify_function(body, self.config, self.scope, declared);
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
        at: Where<'_>,
        parent_type: Option<String>,
        in_test: bool,
    ) -> FunctionAnalysis {
        let name = item_fn.sig.ident.to_string();
        let mut fa = self.classify_and_build(name, at, &item_fn.block, parent_type, &item_fn.sig);
        fa.parameter_count = count_non_self_params(&item_fn.sig);
        fa.has_receiver = item_fn.sig.receiver().is_some();
        fa.is_test = in_test || is_test_scope(&item_fn.attrs, true);
        fa.header = header_start(&item_fn.vis, &item_fn.sig);
        fa.body = opening(&item_fn.block);
        fa.export_name = export_name(&item_fn.attrs);
        fa
    }

    /// Analyze all methods in an impl block.
    /// Integration: orchestrates extract_type_name + per-method analysis in iterator chain.
    fn analyze_impl(
        &self,
        item_impl: &syn::ItemImpl,
        at: Where<'_>,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let type_name = extract_type_name(item_impl);
        let trait_impl = item_impl.trait_.is_some();
        let traits = item_impl.trait_.as_ref().map(|(_, path, _)| {
            let segments: Vec<&syn::PathSegment> = path.segments.iter().collect();
            trait_as_imported(&segments, path.leading_colon.is_some(), at.1)
        });
        let trait_path = traits.as_ref().map(|(imported, _)| imported.clone());
        let trait_spelled = traits.map(|(_, spelled)| spelled);
        item_impl
            .items
            .iter()
            .filter_map(|impl_item| {
                if let ImplItem::Fn(method) = impl_item {
                    let name = method.sig.ident.to_string();
                    let mut fa = self.classify_and_build(
                        name,
                        at,
                        &method.block,
                        type_name.clone(),
                        &with_outer_consts(&method.sig, &item_impl.generics),
                    );
                    fa.parameter_count = count_non_self_params(&method.sig);
                    fa.has_receiver = method.sig.receiver().is_some();
                    fa.is_trait_impl = trait_impl;
                    fa.is_test = in_test || is_test_scope(&method.attrs, true);
                    fa.header = header_start(&method.vis, &method.sig);
                    fa.body = opening(&method.block);
                    fa.export_name = export_name(&method.attrs);
                    fa.trait_path = trait_path.clone();
                    fa.trait_spelled = trait_spelled.clone();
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
        at: Where<'_>,
        in_test: bool,
    ) -> Vec<FunctionAnalysis> {
        let trait_name = item_trait.ident.to_string();
        let trait_path = Some(item_trait.ident.unraw().to_string());
        item_trait
            .items
            .iter()
            .filter_map(|trait_item| {
                if let TraitItem::Fn(method) = trait_item {
                    let block = method.default.as_ref()?;
                    let name = method.sig.ident.to_string();
                    let mut fa = self.classify_and_build(
                        name,
                        at,
                        block,
                        Some(trait_name.clone()),
                        &with_outer_consts(&method.sig, &item_trait.generics),
                    );
                    fa.parameter_count = count_non_self_params(&method.sig);
                    fa.has_receiver = method.sig.receiver().is_some();
                    fa.is_trait_impl = true;
                    fa.is_test = in_test || is_test_scope(&method.attrs, true);
                    fa.header = header_start(&syn::Visibility::Inherited, &method.sig);
                    fa.body = method.default.as_ref().map_or(fa.header, opening);
                    fa.trait_spelled = trait_path.clone();
                    fa.trait_path = trait_path.clone();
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
        in_body: bool,
    ) -> Vec<FunctionAnalysis> {
        let module = item_mod.ident.to_string();
        let items = item_mod.content.iter();
        items
            .flat_map(|(_, items)| {
                let scope = [module_scope(items, in_body)];
                self.analyze_items(items, (file_path, &scope), in_test, in_body)
            })
            .map(|mut fa| {
                fa.qualified_name = format!("{module}::{}", fa.qualified_name);
                fa
            })
            .collect()
    }
}

/// What the functions of a module with `items` see of it: what it imports,
/// and, in a body, its functions too, since no spelling reaches those from
/// outside it.
/// Operation: one choice.
pub(super) fn module_scope(items: &[Item], in_body: bool) -> Vec<LocalFn> {
    match in_body {
        true => declared_among(items.iter()),
        false => imported_among(items),
    }
}

/// Where a block's `{` stands: line and 0-based column.
/// Operation: span lookup.
fn opening(block: &syn::Block) -> (usize, usize) {
    let at = block.brace_token.span.open().start();
    (at.line, at.column)
}

/// The symbol name `#[export_name = "…"]` (also `#[unsafe(export_name =
/// "…")]`) gives a function. Behind a `cfg_attr` it is not read: the
/// function is then looked for under its own name, and an lcov run is
/// missed at worst.
/// Operation: attribute scan.
fn export_name(attrs: &[syn::Attribute]) -> Option<String> {
    let named = |meta: &syn::Meta| -> Option<String> {
        let syn::Meta::NameValue(pair) = meta else {
            return None;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(name),
            ..
        }) = &pair.value
        else {
            return None;
        };
        pair.path.is_ident("export_name").then(|| name.value())
    };
    let wrapped = |attr: &syn::Attribute| {
        let inner = attr
            .path()
            .is_ident("unsafe")
            .then(|| attr.parse_args::<syn::Meta>());
        inner.and_then(Result::ok).and_then(|meta| named(&meta))
    };
    attrs
        .iter()
        .find_map(|a| named(&a.meta).or_else(|| wrapped(a)))
}

/// Where a function's header starts: the line and 0-based column of its
/// visibility, or else of the first word of its signature (`const`, `async`,
/// `unsafe`, `extern`, `fn`). Attributes are no part of it.
/// Operation: span lookup.
fn header_start(vis: &syn::Visibility, sig: &syn::Signature) -> (usize, usize) {
    let visibility = match vis {
        syn::Visibility::Public(token) => Some(token.span),
        syn::Visibility::Restricted(r) => Some(r.pub_token.span),
        syn::Visibility::Inherited => None,
    };
    let first = visibility
        .or(sig.constness.map(|t| t.span))
        .or(sig.asyncness.map(|t| t.span))
        .or(sig.unsafety.map(|t| t.span))
        .or(sig.abi.as_ref().map(|abi| abi.extern_token.span))
        .unwrap_or(sig.fn_token.span)
        .start();
    (first.line, first.column)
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
