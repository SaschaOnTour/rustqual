//! Code no one sees in test code: what a macro of another crate writes
//! without being handed a name (`suite::test_parser!()`), or what `include!`
//! puts in place. It can name a function of its file only by knowing it, and
//! test suites generated from data do call a helper of the file by its name.
//! In production such a macro is a doctest of the README or a generated table
//! (`doc_comment::doctest!`, `include!(concat!(env!("OUT_DIR"), …))`), which
//! calls nothing of the file: taking it as a caller there hid thousands of
//! dead functions in the registry.

use std::collections::HashSet;

use syn::visit::Visit;

use crate::adapters::shared::cfg_test::is_test_scope;
use crate::adapters::shared::item_shape::item_attrs;

/// Whether a file holds, among the items of its test code, a macro that
/// writes such code. The workspace's own macros are read where they are
/// defined.
/// Operation: one walk, no own calls.
pub(crate) fn writes_unseen_code(
    file: &syn::File,
    own_macros: &HashSet<String>,
    in_test_file: bool,
) -> bool {
    let mut finder = Finder {
        own_macros,
        in_test: in_test_file,
        found: false,
    };
    finder.visit_file(file);
    finder.found
}

struct Finder<'a> {
    own_macros: &'a HashSet<String>,
    in_test: bool,
    found: bool,
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let before = self.in_test;
        let is_fn = matches!(node, syn::Item::Fn(_));
        self.in_test |= is_test_scope(item_attrs(node), is_fn);
        syn::visit::visit_item(self, node);
        self.in_test = before;
    }

    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        let name = node.mac.path.segments.last().map(|s| s.ident.to_string());
        let name = name.unwrap_or_default();
        // A definition (`macro_rules! name`) writes nothing here.
        let is_definition = node.ident.is_some();
        let hands_no_name = || names_nothing(&node.mac.tokens);
        let is_foreign = !self.own_macros.contains(&name);
        let writes = name == "include" || is_foreign && hands_no_name();
        self.found |= self.in_test && !is_definition && writes;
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
