//! Code no one sees in test code: what a macro of another crate writes in
//! the place of items without being handed a name (`suite::test_parser!()`),
//! or what `include!` puts in place, as items, a statement or an expression.
//! It can use a declaration of its file only by knowing it, and test suites
//! generated from data do call a helper of the file by its name, build its
//! types and read their fields.
//! In production such a macro is a doctest of the README or a generated table
//! (`doc_comment::doctest!`, `include!(concat!(env!("OUT_DIR"), …))`), which
//! calls nothing of the file: taking it as a caller there hid thousands of
//! dead functions in the registry.

use std::collections::HashSet;

use syn::ext::IdentExt;
use syn::visit::Visit;

use crate::adapters::shared::cfg_test::is_test_scope;
use crate::adapters::shared::item_shape::{
    expr_attrs, impl_item_attrs, item_attrs, stmt_attrs, trait_item_attrs,
};

/// Whether a file holds, among the items of its test code, a macro that
/// writes such code. The workspace's own macros are read where they are
/// defined.
/// Operation: one walk, no own calls.
pub(crate) fn writes_unseen_code(
    file: &syn::File,
    own_macros: &HashSet<String>,
    in_test_file: bool,
) -> bool {
    let mut names = IncludeNames::default();
    names.visit_file(file);
    let mut finder = Finder {
        own_macros,
        includes: names.0,
        in_test: in_test_file,
        found: false,
    };
    finder.visit_file(file);
    finder.found
}

/// The names `include!` goes by in a file: its own, and what a `use … as`
/// of it calls it, wherever that stands.
struct IncludeNames(HashSet<String>);

impl Default for IncludeNames {
    fn default() -> Self {
        Self(HashSet::from(["include".to_string()]))
    }
}

impl<'ast> Visit<'ast> for IncludeNames {
    fn visit_use_rename(&mut self, node: &'ast syn::UseRename) {
        if node.ident.unraw() == "include" {
            self.0.insert(node.rename.unraw().to_string());
        }
    }
}

struct Finder<'a> {
    own_macros: &'a HashSet<String>,
    includes: HashSet<String>,
    in_test: bool,
    found: bool,
}

impl Finder<'_> {
    /// Walk with the test context `attrs` give.
    /// Operation: save, set, restore.
    fn scoped(&mut self, attrs: &[syn::Attribute], is_fn: bool, walk: impl FnOnce(&mut Self)) {
        let before = self.in_test;
        self.in_test |= is_test_scope(attrs, is_fn);
        walk(self);
        self.in_test = before;
    }

    /// Whether a macro path names `include!`.
    /// Operation: lookup.
    fn is_include(&self, path: &syn::Path) -> bool {
        let last = path.segments.last();
        last.is_some_and(|s| self.includes.contains(&s.ident.unraw().to_string()))
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let is_fn = matches!(node, syn::Item::Fn(_));
        self.scoped(item_attrs(node), is_fn, |v| syn::visit::visit_item(v, node));
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let is_fn = matches!(node, syn::ImplItem::Fn(_));
        let walk = |v: &mut Self| syn::visit::visit_impl_item(v, node);
        self.scoped(impl_item_attrs(node), is_fn, walk);
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let walk = |v: &mut Self| syn::visit::visit_trait_item(v, node);
        self.scoped(trait_item_attrs(node), false, walk);
    }

    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        self.scoped(stmt_attrs(node), false, |v| syn::visit::visit_stmt(v, node));
    }

    fn visit_expr(&mut self, node: &'ast syn::Expr) {
        self.scoped(expr_attrs(node), false, |v| syn::visit::visit_expr(v, node));
    }

    fn visit_arm(&mut self, node: &'ast syn::Arm) {
        self.scoped(&node.attrs, false, |v| syn::visit::visit_arm(v, node));
    }

    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        let name = node.mac.path.segments.last().map(|s| s.ident.to_string());
        let name = name.unwrap_or_default();
        // A definition (`macro_rules! name`) writes nothing here.
        let is_definition = node.ident.is_some();
        let hands_no_name = || names_nothing(&node.mac.tokens);
        let is_foreign = !self.own_macros.contains(&name);
        let writes = self.is_include(&node.mac.path) || is_foreign && hands_no_name();
        self.found |= self.in_test && !is_definition && writes;
    }

    /// `include!` as a statement or an expression of a test, also inside
    /// another macro's input (`assert_eq!(include!("a.inc"), 1)`).
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let is_include = self.is_include(&node.path);
        self.found |= self.in_test && (is_include || includes(&node.tokens, &self.includes));
    }
}

/// Whether tokens hold `include!`, under one of its `names`, at any depth.
/// Operation: token walk over a stack, no own calls.
fn includes(tokens: &proc_macro2::TokenStream, names: &HashSet<String>) -> bool {
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<proc_macro2::TokenTree> = stream.into_iter().collect();
        for (at, tree) in trees.iter().enumerate() {
            match tree {
                proc_macro2::TokenTree::Ident(name)
                    if names.contains(&name.unraw().to_string()) =>
                {
                    let bang = trees.get(at + 1);
                    if matches!(bang, Some(proc_macro2::TokenTree::Punct(p)) if p.as_char() == '!')
                    {
                        return true;
                    }
                }
                proc_macro2::TokenTree::Group(group) => stack.push(group.stream()),
                _ => {}
            }
        }
    }
    false
}

/// Whether tokens hold no name at any depth: texts and numbers only.
/// Operation: token walk over a stack, no own calls.
fn names_nothing(tokens: &proc_macro2::TokenStream) -> bool {
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        for tree in stream {
            match tree {
                proc_macro2::TokenTree::Ident(_) => return false,
                proc_macro2::TokenTree::Group(group) => stack.push(group.stream()),
                _ => {}
            }
        }
    }
    true
}
