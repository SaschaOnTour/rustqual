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

use super::include_names::{IncludeScopes, Includes};
use crate::adapters::shared::cfg_test::{has_test_attr, is_test_code};
use crate::adapters::shared::item_shape::{
    expr_attrs, impl_item_attrs, item_attrs, stmt_attrs, trait_item_attrs,
};

/// Whether a file holds, among the items of its test code, a macro that
/// writes such code. The workspace's own macros are read where they are
/// defined; `includes` says which names `include!` goes by.
/// Operation: one walk, no own calls.
pub(super) fn writes_unseen_code(
    file: &syn::File,
    own_macros: &HashSet<String>,
    includes: &Includes,
    in_test_file: bool,
) -> bool {
    let mut finder = Finder {
        own_macros,
        includes: IncludeScopes::new(includes),
        in_test: in_test_file,
        found: false,
    };
    finder.visit_file(file);
    finder.found
}

struct Finder<'a> {
    own_macros: &'a HashSet<String>,
    includes: IncludeScopes<'a>,
    in_test: bool,
    found: bool,
}

impl Finder<'_> {
    /// Walk with the test context `attrs` give: test code, or a function a
    /// test build runs as a test, though it is production code besides
    /// (`cfg_attr(test, test)`): what it includes runs in the test build.
    /// Operation: save, set, restore.
    fn scoped(&mut self, attrs: &[syn::Attribute], is_fn: bool, walk: impl FnOnce(&mut Self)) {
        let before = self.in_test;
        self.in_test |= is_test_code(attrs, is_fn) || (is_fn && has_test_attr(attrs));
        walk(self);
        self.in_test = before;
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_file(&mut self, node: &'ast syn::File) {
        self.includes.enter_module(&node.items);
        syn::visit::visit_file(self, node);
        self.includes.leave(false);
    }

    /// A module sees none of the `use`s around it; what a `#[macro_use]`
    /// one defines stays in textual scope after it.
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let items = node.content.as_ref().map_or(&[][..], |(_, items)| items);
        let macro_use = node.attrs.iter().any(|a| a.path().is_ident("macro_use"));
        self.includes.enter_module(items);
        syn::visit::visit_item_mod(self, node);
        self.includes.leave(macro_use);
    }

    fn visit_block(&mut self, node: &'ast syn::Block) {
        self.includes.enter_block(node);
        syn::visit::visit_block(self, node);
        self.includes.leave(false);
    }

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
        // A definition (`macro_rules! name`) writes nothing here; it is in
        // textual scope from here on.
        if let Some(defined) = &node.ident {
            self.includes.define(defined.unraw().to_string());
            return;
        }
        let hands_no_name = || names_nothing(&node.mac.tokens);
        let is_foreign = !self.own_macros.contains(&name);
        let writes = self.includes.is_include(&node.mac.path) || is_foreign && hands_no_name();
        self.found |= self.in_test && writes;
    }

    /// `include!` as a statement or an expression of a test, also inside
    /// another macro's input (`assert_eq!(include!("a.inc"), 1)`).
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let is_include = self.includes.is_include(&node.path);
        let holds = || self.includes.holds_include(&node.tokens);
        self.found |= self.in_test && (is_include || holds());
    }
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
