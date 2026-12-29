use super::BoilerplateFind;
use crate::config::sections::BoilerplateConfig;
use std::collections::BTreeMap;
use syn::spanned::Spanned;
use syn::visit::Visit;

/// Minimum named fields per construction to be worth flagging.
const MIN_FIELDS: usize = 3;
/// Minimum same-type constructions in one function body.
const MIN_CONSTRUCTIONS: usize = 2;
/// Minimum field overlap ratio between any two constructions.
const MIN_OVERLAP_RATIO: f64 = 0.5;

struct Collector {
    entries: Vec<(String, Vec<String>, usize)>,
}

impl<'ast> Visit<'ast> for Collector {
    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        if node.rest.is_some() {
            syn::visit::visit_expr_struct(self, node);
            return;
        }
        let type_name = node
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
        let fields: Vec<String> = node
            .fields
            .iter()
            .filter_map(|f| match &f.member {
                syn::Member::Named(ident) => Some(ident.to_string()),
                _ => None,
            })
            .collect();
        if fields.len() >= MIN_FIELDS {
            self.entries
                .push((type_name, fields, node.path.span().start().line));
        }
        syn::visit::visit_expr_struct(self, node);
    }

    /// A function declared in the body is a function of its own, and so are
    /// those of an `impl`, a trait or a module there: `Bodies` hands each over
    /// on its own.
    fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
    fn visit_item_impl(&mut self, _: &'ast syn::ItemImpl) {}
    fn visit_item_trait(&mut self, _: &'ast syn::ItemTrait) {}
    fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}
}

/// Every function body of a file with where the function's name stands, at
/// any depth: in a module, an `impl`, a trait's default method, a body.
#[derive(Default)]
struct Bodies<'ast> {
    found: Vec<(&'ast syn::Block, proc_macro2::LineColumn)>,
}

impl<'ast> Visit<'ast> for Bodies<'ast> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.found.push((&f.block, f.sig.ident.span().start()));
        syn::visit::visit_item_fn(self, f);
    }

    fn visit_impl_item_fn(&mut self, m: &'ast syn::ImplItemFn) {
        self.found.push((&m.block, m.sig.ident.span().start()));
        syn::visit::visit_impl_item_fn(self, m);
    }

    fn visit_trait_item_fn(&mut self, m: &'ast syn::TraitItemFn) {
        if let Some(block) = &m.default {
            self.found.push((block, m.sig.ident.span().start()));
        }
        syn::visit::visit_trait_item_fn(self, m);
    }
}

/// Detect functions with multiple struct constructions sharing fields, every
/// function on its own.
/// Integration: hands every function body to `repetitive_in`.
pub(super) fn check_repetitive_struct_update(
    parsed: &[(String, String, syn::File)],
    config: &BoilerplateConfig,
) -> Vec<BoilerplateFind> {
    pattern_guard!("BP-009", config);

    let mut findings = Vec::new();
    parsed.iter().for_each(|(file, _, syntax)| {
        let mut bodies = Bodies::default();
        bodies.visit_file(syntax);
        let found = bodies.found.into_iter();
        findings.extend(found.filter_map(|(block, at)| repetitive_in(block, file, at)));
    });
    findings
}

/// The finding for the function named at `fn_at`, if its body builds one
/// type twice with mostly the same fields.
/// Operation: block-level visitor + grouping + overlap analysis.
fn repetitive_in(
    block: &syn::Block,
    file: &str,
    fn_at: proc_macro2::LineColumn,
) -> Option<BoilerplateFind> {
    let mut c = Collector {
        entries: Vec::new(),
    };
    syn::visit::visit_block(&mut c, block);

    let mut by_type: BTreeMap<&str, Vec<&[String]>> = BTreeMap::new();
    c.entries
        .iter()
        .for_each(|(t, f, _)| by_type.entry(t.as_str()).or_default().push(f.as_slice()));

    let found = by_type.into_iter().find_map(|(type_name, groups)| {
        if groups.len() < MIN_CONSTRUCTIONS {
            return None;
        }
        let a: std::collections::HashSet<&str> = groups[0].iter().map(|s| s.as_str()).collect();
        let b: std::collections::HashSet<&str> = groups[1].iter().map(|s| s.as_str()).collect();
        let overlap = a.intersection(&b).count();
        let min_len = a.len().min(b.len()).max(1);
        (overlap as f64 / min_len as f64 >= MIN_OVERLAP_RATIO).then(|| BoilerplateFind {
            pattern_id: "BP-009".to_string(),
            file: file.to_string(),
            line: fn_at.line,
            function_column: Some(fn_at.column),
            struct_name: Some(type_name.to_string()),
            description: format!(
                "{} constructions of `{}` with overlapping fields",
                groups.len(),
                type_name
            ),
            suggestion: "Use struct update syntax: `Type { changed, ..base }`".to_string(),
            suppressed: false,
        })
    });
    found
}
