//! What names the built-in `#[test]`: a build without the harness drops the
//! node it stands on.

use syn::ext::IdentExt;
use syn::visit::Visit;

use super::super::cfg_formula::{Formula, TEST};
use super::super::cfg_test::{cfg_attr_parts, present};

/// What names the built-in `#[test]` in one file.
pub(super) struct Harness {
    /// Whether the bare `test` does: not where a `use` anywhere in the file
    /// gives that name (`use mac::passthrough as test;`), which makes it an
    /// attribute macro that may keep its item in every build.
    bare: bool,
}

impl Harness {
    /// Operation: one walk over the file's `use`s.
    pub(super) fn of(file: &syn::File) -> Self {
        let mut uses = TestUses(false);
        uses.visit_file(file);
        Self { bare: !uses.0 }
    }

    /// When a node with `attrs` is there: its `cfg`s, and `test` where it
    /// has the built-in `#[test]`.
    /// Operation: fold, own call in the closure.
    pub(super) fn presence_of(&self, attrs: &[syn::Attribute]) -> Formula {
        let under = |attr: &syn::Attribute| self.under(&attr.meta);
        let harness = attrs.iter().map(under).fold(Formula::False, Formula::or);
        present(attrs).and(harness.not().or(Formula::atom(TEST)))
    }

    // qual:recursive
    /// Where `meta` gives its node the built-in `#[test]`: always for the
    /// attribute itself, under its condition for a `cfg_attr` that adds it.
    /// Operation: path check, the added attributes by recursion.
    pub(super) fn under(&self, meta: &syn::Meta) -> Formula {
        if self.is_builtin(meta.path()) {
            return Formula::True;
        }
        let Some((condition, added)) = cfg_attr_parts(meta) else {
            return Formula::False;
        };
        let added = added.iter().map(|meta| self.under(meta));
        condition.and(added.fold(Formula::False, Formula::or))
    }

    /// Whether `path` names the built-in `#[test]`: `test` (also `r#test`)
    /// where the file imports no other `test`, or its path through a prelude
    /// of the standard library (`core::prelude::v1::test`,
    /// `std::prelude::rust_2021::test`).
    /// Operation: segment comparison.
    pub(super) fn is_builtin(&self, path: &syn::Path) -> bool {
        let names: Vec<String> = path
            .segments
            .iter()
            .map(|s| s.ident.unraw().to_string())
            .collect();
        match names.as_slice() {
            [test] => self.bare && test == TEST,
            path => is_prelude_test(path),
        }
    }
}

/// The preludes of the standard library.
const PRELUDES: [&str; 5] = ["v1", "rust_2015", "rust_2018", "rust_2021", "rust_2024"];

/// Whether a `use` gives the name `test` to something other than the
/// built-in attribute: one no build has gives nothing, and one of the
/// prelude's `test` (`use core::prelude::v1::test;`) gives the built-in.
struct TestUses(bool);

impl<'ast> Visit<'ast> for TestUses {
    fn visit_item(&mut self, node: &'ast syn::Item) {
        // What no build has (`#[cfg(any())] mod m { use x::test; }`) gives
        // nothing.
        if present(super::super::item_shape::item_attrs(node)).can_hold() {
            syn::visit::visit_item(self, node);
        }
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        let in_some_build = present(&node.attrs).can_hold();
        self.0 |= in_some_build && gives_test(&node.tree, &mut Vec::new());
    }
}

// qual:recursive
/// Whether `tree`, under the path `above`, gives the name `test` to
/// something other than the prelude's, as a leaf or a rename.
/// Operation: tree walk.
fn gives_test(tree: &syn::UseTree, above: &mut Vec<String>) -> bool {
    let builtin = |above: &[String], name: &syn::Ident| {
        let mut path: Vec<String> = above.to_vec();
        path.push(name.unraw().to_string());
        is_prelude_test(&path)
    };
    match tree {
        syn::UseTree::Path(path) => {
            above.push(path.ident.unraw().to_string());
            let gives = gives_test(&path.tree, above);
            above.pop();
            gives
        }
        syn::UseTree::Group(group) => group.items.iter().any(|t| gives_test(t, above)),
        syn::UseTree::Name(name) => name.ident.unraw() == TEST && !builtin(above, &name.ident),
        syn::UseTree::Rename(rename) => {
            rename.rename.unraw() == TEST && !builtin(above, &rename.ident)
        }
        syn::UseTree::Glob(_) => false,
    }
}

/// Whether `path` is the built-in `test` through a prelude of the standard
/// library: `core::prelude::v1::test`, `std::prelude::rust_2021::test`.
/// Operation: segment comparison.
fn is_prelude_test(path: &[String]) -> bool {
    match path {
        [root, prelude, edition, test] => {
            matches!(root.as_str(), "core" | "std")
                && prelude == "prelude"
                && PRELUDES.contains(&edition.as_str())
                && test == TEST
        }
        _ => false,
    }
}
