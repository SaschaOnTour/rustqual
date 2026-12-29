//! The items declared inside a block: a function inside a function, an `impl`
//! inside a function. Each of their functions is a function of its own, measured
//! on its own; the body around them is measured without them (#76).

use syn::visit::Visit;

use super::types::Enclosing;
use crate::adapters::shared::cfg_test::{has_cfg_test, is_test_scope};
use crate::adapters::shared::item_shape::{item_attrs, stmt_attrs};

/// An item a block declares, and where it stands.
pub(super) struct InBody<'ast> {
    pub(super) item: &'ast syn::Item,
    /// Whether it is test code.
    pub(super) in_test: bool,
    /// The inline modules around it, outermost first.
    pub(super) modules: Vec<String>,
    /// The outermost function whose body holds it; none for the body of a
    /// `const` or `static` outside any function.
    pub(super) owner: Option<Enclosing>,
}

/// Every item of a file that a block declares, at any depth. An item nested in
/// one of those is found too, but not twice: the analyser reads functions only
/// from the items given, never from a body.
/// Operation: one walk, no own calls.
pub(super) fn items_in_blocks(file: &syn::File, file_in_test: bool) -> Vec<InBody<'_>> {
    let mut walk = InBlocks {
        found: Vec::new(),
        test: vec![file_in_test],
        modules: Vec::new(),
        owner: None,
    };
    walk.visit_file(file);
    walk.found
}

struct InBlocks<'ast> {
    found: Vec<InBody<'ast>>,
    /// Whether the code at each depth is test code; the last entry counts.
    test: Vec<bool>,
    modules: Vec<String>,
    /// The outermost function the walk is in.
    owner: Option<Enclosing>,
}

impl InBlocks<'_> {
    /// Trivial: the top of the stack.
    fn in_test(&self) -> bool {
        self.test.last().copied().unwrap_or(false)
    }

    /// Walk a node under its test scope: a function in it is test code
    /// where only a test build has the node.
    /// Operation: stack bookkeeping around the walk in `inner`.
    fn under(&mut self, attrs: &[syn::Attribute], inner: impl FnOnce(&mut Self)) {
        let test = self.in_test() || is_test_scope(attrs, false);
        self.test.push(test);
        inner(self);
        self.test.pop();
    }

    /// Walk a function's body under its test scope, as its owner if it is the
    /// outermost one.
    /// Operation: stack bookkeeping around the walk in `inner`.
    fn in_function(
        &mut self,
        name: &syn::Ident,
        attrs: &[syn::Attribute],
        inner: impl FnOnce(&mut Self),
    ) {
        let test = self.in_test() || is_test_scope(attrs, true);
        self.test.push(test);
        let outermost = self.owner.is_none();
        if outermost {
            let at = name.span().start();
            self.owner = Some(Enclosing {
                name: name.to_string(),
                line: at.line,
                column: at.column,
            });
        }
        inner(self);
        if outermost {
            self.owner = None;
        }
        self.test.pop();
    }
}

impl<'ast> Visit<'ast> for InBlocks<'ast> {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let in_test = self.in_test();
        let owner = self.owner.clone();
        let items = block.stmts.iter().filter_map(|stmt| match stmt {
            syn::Stmt::Item(item) => Some(item),
            _ => None,
        });
        let found = items.map(|item| InBody {
            item,
            in_test: in_test || is_test_scope(item_attrs(item), true),
            modules: self.modules.clone(),
            owner: owner.clone(),
        });
        self.found.extend(found.collect::<Vec<_>>());
        syn::visit::visit_block(self, block);
    }

    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.in_function(&f.sig.ident, &f.attrs, |walk| {
            syn::visit::visit_item_fn(walk, f)
        });
    }

    fn visit_impl_item_fn(&mut self, m: &'ast syn::ImplItemFn) {
        self.in_function(&m.sig.ident, &m.attrs, |walk| {
            syn::visit::visit_impl_item_fn(walk, m)
        });
    }

    fn visit_trait_item_fn(&mut self, m: &'ast syn::TraitItemFn) {
        self.in_function(&m.sig.ident, &m.attrs, |walk| {
            syn::visit::visit_trait_item_fn(walk, m)
        });
    }

    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        self.modules.push(m.ident.to_string());
        syn::visit::visit_item_mod(self, m);
        self.modules.pop();
    }

    /// Every item only a test build has is test code, whatever it is: a
    /// function in a `const`, a `static`, an array length or a discriminant
    /// of it is too.
    fn visit_item(&mut self, item: &'ast syn::Item) {
        self.under(item_attrs(item), |walk| syn::visit::visit_item(walk, item));
    }

    fn visit_variant(&mut self, v: &'ast syn::Variant) {
        self.under(&v.attrs, |walk| syn::visit::visit_variant(walk, v));
    }

    fn visit_field(&mut self, f: &'ast syn::Field) {
        self.under(&f.attrs, |walk| syn::visit::visit_field(walk, f));
    }

    fn visit_impl_item_const(&mut self, c: &'ast syn::ImplItemConst) {
        self.under(&c.attrs, |walk| syn::visit::visit_impl_item_const(walk, c));
    }

    fn visit_trait_item_const(&mut self, c: &'ast syn::TraitItemConst) {
        self.under(&c.attrs, |walk| syn::visit::visit_trait_item_const(walk, c));
    }

    /// A statement only a test build has is test code; an item is decided by
    /// its own visit.
    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        let own = !matches!(stmt, syn::Stmt::Item(_)) && has_cfg_test(stmt_attrs(stmt));
        let test = self.in_test() || own;
        self.test.push(test);
        syn::visit::visit_stmt(self, stmt);
        self.test.pop();
    }
}
