//! The items declared inside a block: a function inside a function, an `impl`
//! inside a function. Each of their functions is a function of its own, measured
//! on its own; the body around them is measured without them (#76).

use std::collections::BTreeSet;

use syn::visit::Visit;

use super::local_items::{declared_in, imported_among, LocalFn};
use super::module_scope;
use super::types::Enclosing;
use crate::adapters::shared::cfg_test::{has_cfg_test, is_test_scope};
use crate::adapters::shared::item_shape::{expr_attrs, item_attrs, stmt_attrs};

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
    /// The names rustc writes in front of it in a symbol: the modules,
    /// functions, types and traits around it, outermost first.
    pub(super) path: Vec<String>,
    /// The functions the blocks around it declare, its own block's last.
    pub(super) visible: Vec<Vec<LocalFn>>,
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
        path: Vec::new(),
        visible: vec![imported_among(&file.items)],
        in_block: false,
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
    /// The names around the walk, as a symbol has them.
    path: Vec<String>,
    /// The names the file, the modules and the blocks around the walk bring
    /// into scope.
    visible: Vec<Vec<LocalFn>>,
    /// Whether the walk is in a block, not directly in a module or a file.
    in_block: bool,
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
        self.path.push(name.to_string());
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
        self.path.pop();
        self.test.pop();
    }
}

impl<'ast> Visit<'ast> for InBlocks<'ast> {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let was_in_block = std::mem::replace(&mut self.in_block, true);
        self.visible.push(declared_in(block));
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
            path: self.path.clone(),
            visible: self.visible.clone(),
        });
        self.found.extend(found.collect::<Vec<_>>());
        syn::visit::visit_block(self, block);
        self.visible.pop();
        self.in_block = was_in_block;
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

    /// A module sees none of the names the blocks around it bring in, only
    /// its own (`module_scope`).
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        self.modules.push(m.ident.to_string());
        self.path.push(m.ident.to_string());
        let items = m
            .content
            .as_ref()
            .map_or(&[][..], |(_, items)| items.as_slice());
        let in_body = self.owner.is_some() || self.in_block;
        let own = vec![module_scope(items, in_body)];
        let outside = std::mem::replace(&mut self.visible, own);
        let was_in_block = std::mem::replace(&mut self.in_block, false);
        syn::visit::visit_item_mod(self, m);
        self.in_block = was_in_block;
        self.visible = outside;
        self.path.pop();
        self.modules.pop();
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        let names = super::impl_symbol_path(i);
        let depth = self.path.len();
        self.path.extend(names);
        syn::visit::visit_item_impl(self, i);
        self.path.truncate(depth);
    }

    fn visit_item_trait(&mut self, t: &'ast syn::ItemTrait) {
        self.path.push(t.ident.to_string());
        syn::visit::visit_item_trait(self, t);
        self.path.pop();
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

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.under(&arm.attrs, |walk| syn::visit::visit_arm(walk, arm));
    }

    fn visit_expr(&mut self, expr: &'ast syn::Expr) {
        self.under(expr_attrs(expr), |walk| syn::visit::visit_expr(walk, expr));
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

/// The lines of the bodies of the functions declared in `body`, at any depth
/// (in a block, an `impl`, a trait's default methods, a module): each is
/// measured on its own (`items_in_blocks`) over exactly those lines, so the
/// function around them is as long as what is left. A signature with its
/// doc and attributes, a local `struct`, `const` or `use`, a trait's
/// signatures stay the body's.
/// Operation: a walk that stops at each function body.
pub(super) fn lines_of_items(body: &syn::Block) -> BTreeSet<usize> {
    struct Bodies(BTreeSet<usize>);
    impl Bodies {
        fn take(&mut self, block: &syn::Block) {
            let (open, close) = (
                block.brace_token.span.open(),
                block.brace_token.span.close(),
            );
            self.0.extend(open.start().line..=close.end().line);
        }
    }
    impl<'ast> Visit<'ast> for Bodies {
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            self.take(&f.block);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            self.take(&f.block);
        }
        fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
            if let Some(block) = &f.default {
                self.take(block);
            }
        }
    }
    let mut bodies = Bodies(BTreeSet::new());
    bodies.visit_block(body);
    bodies.0
}
