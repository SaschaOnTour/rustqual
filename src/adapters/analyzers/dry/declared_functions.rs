//! The functions the workspace declares, with what decides whether one is
//! judged: test code, a lint level, an export, its kind of call.

use std::collections::HashSet;

use syn::visit::Visit;

use super::allow_scope::{is_export_root, AllowScope, DeclarationScope};
use super::inherited_allow::InheritedLevels;
use super::locals::block_functions;
use super::{has_test_attr, is_test_code, qualify_name};
use crate::adapters::shared::cfg_test::has_foreign_attribute;
use crate::adapters::shared::declared_function::{scoped_key, CallForm, DeclaredFunction};
use crate::adapters::shared::file_visitor::FileVisitor;
use crate::adapters::shared::item_shape::{
    expr_attrs, impl_item_attrs, item_attrs, stmt_attrs, trait_item_attrs,
};

/// AST visitor that collects all declared function/method names with metadata.
pub(crate) struct DeclaredFnCollector {
    pub(crate) file: String,
    pub(crate) functions: Vec<DeclaredFunction>,
    in_test: bool,
    parent_type: Option<String>,
    is_trait_impl: bool,
    /// In an `impl` block whose attribute exports its methods.
    exported: bool,
    /// In a module, `impl` or trait an attribute macro stands on, which may
    /// write code that calls its functions.
    under_macro: bool,
    /// Inside a function body or an inline module: no `fn main` there is a
    /// program's entry point.
    nested: bool,
    /// Where the functions blocks of this file declare stand: a call that
    /// sees one records its own key (`scoped_key`).
    block_fns: HashSet<(usize, usize)>,
    allow: AllowScope,
    /// The `dead_code` level each file arrives with, from the module that
    /// declares it — a lint level does not stop at a file boundary.
    inherited: InheritedLevels,
    /// The files that are test code as a whole (`cfg_test_files`).
    test_files: std::collections::HashSet<String>,
}

impl DeclaredFnCollector {
    pub(crate) fn new(
        inherited: InheritedLevels,
        test_files: &std::collections::HashSet<String>,
    ) -> Self {
        Self {
            test_files: test_files.clone(),
            file: String::new(),
            functions: Vec::new(),
            in_test: false,
            parent_type: None,
            is_trait_impl: false,
            exported: false,
            under_macro: false,
            nested: false,
            block_fns: HashSet::new(),
            allow: AllowScope::default(),
            inherited,
        }
    }
}

impl FileVisitor for DeclaredFnCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.in_test = self.test_files.contains(file_path);
        let inherited = self
            .inherited
            .get(file_path)
            .cloned()
            .unwrap_or_else(crate::adapters::shared::mount_conditions::Arrival::everywhere);
        self.allow = AllowScope::with_baseline(inherited);
        self.parent_type = None;
        self.is_trait_impl = false;
        self.nested = false;
        self.block_fns.clear();
    }
}

impl DeclaredFnCollector {
    /// Walk a function's body: a function declared there is a free function
    /// of its own, whatever `impl` or trait the outer one belongs to.
    /// Operation: context swap around the walk.
    fn in_body(&mut self, walk: impl FnOnce(&mut Self)) {
        let parent = self.parent_type.take();
        let is_trait_impl = std::mem::take(&mut self.is_trait_impl);
        let exported = std::mem::take(&mut self.exported);
        let nested = std::mem::replace(&mut self.nested, true);
        walk(self);
        self.parent_type = parent;
        self.is_trait_impl = is_trait_impl;
        self.exported = exported;
        self.nested = nested;
    }
}

impl DeclarationScope for DeclaredFnCollector {
    /// Operation: two borrows.
    fn scope(&mut self) -> (&mut bool, &mut AllowScope) {
        (&mut self.in_test, &mut self.allow)
    }
}

impl<'ast> Visit<'ast> for DeclaredFnCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let name = syn::ext::IdentExt::unraw(&node.sig.ident).to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            is_main: name == "main" && !self.nested,
            scope_key: (self.block_fns.contains(&(start.line, start.column)))
                .then(|| scoped_key(&name, &self.file, (start.line, start.column))),
            is_test: self.in_test || is_test_code(&node.attrs, true),
            is_test_entry: self.under_macro
                || has_test_attr(&node.attrs)
                || has_foreign_attribute(&node.attrs),
            runs_as_test: has_test_attr(&node.attrs),
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self
                .allow
                .covers(&node.attrs, self.in_test || is_test_code(&node.attrs, true)),
            name,
            file: self.file.clone(),
            line: start.line,
            column: start.column,
            ..Default::default()
        });
        self.in_body(|c| syn::visit::visit_item_fn(c, node));
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let prev_parent = self.parent_type.take();
        let prev_is_trait = self.is_trait_impl;
        let is_export = || is_export_root(&node.attrs);
        let prev_exported = std::mem::replace(&mut self.exported, is_export());

        self.is_trait_impl = node.trait_.is_some();
        if let syn::Type::Path(tp) = &*node.self_ty {
            if let Some(seg) = tp.path.segments.last() {
                self.parent_type = Some(syn::ext::IdentExt::unraw(&seg.ident).to_string());
            }
        }

        syn::visit::visit_item_impl(self, node);

        self.parent_type = prev_parent;
        self.is_trait_impl = prev_is_trait;
        self.exported = prev_exported;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let name = syn::ext::IdentExt::unraw(&node.sig.ident).to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            scope_key: (self.block_fns.contains(&(start.line, start.column)))
                .then(|| scoped_key(&name, &self.file, (start.line, start.column))),
            is_test: self.in_test || is_test_code(&node.attrs, true),
            is_test_entry: self.under_macro
                || has_test_attr(&node.attrs)
                || has_foreign_attribute(&node.attrs),
            runs_as_test: has_test_attr(&node.attrs),
            is_trait_impl: self.is_trait_impl,
            call_form: CallForm::of_item(&node.sig),
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self
                .allow
                .covers(&node.attrs, self.in_test || is_test_code(&node.attrs, true))
                || self.exported,
            name,
            file: self.file.clone(),
            line: start.line,
            column: start.column,
            ..Default::default()
        });
        self.in_body(|c| syn::visit::visit_impl_item_fn(c, node));
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            let name = syn::ext::IdentExt::unraw(&node.sig.ident).to_string();
            let start = node.sig.ident.span().start();
            self.functions.push(DeclaredFunction {
                qualified_name: qualify_name(&self.parent_type, &name),
                is_test: self.in_test,
                is_trait_impl: true,
                call_form: CallForm::of_item(&node.sig),
                is_pub: true,
                dead_code_exempt: false,
                name,
                file: self.file.clone(),
                line: start.line,
                column: start.column,
                ..Default::default()
            });
        }
        self.in_body(|c| syn::visit::visit_trait_item_fn(c, node));
    }

    fn visit_file(&mut self, node: &'ast syn::File) {
        self.allow.enter_file(&node.attrs);
        syn::visit::visit_file(self, node);
    }

    /// Every item goes through here, so the two scope-forming attributes are
    /// handled once instead of on the handful of shapes that happen to need an
    /// override: `#[cfg(test)]` on a const or a `use` scopes exactly as it does
    /// on a function, and a lint level set on an `impl` or a function covers
    /// what is declared inside it. An attribute macro on a module, `impl` or
    /// trait may write code that calls what is inside (`under_macro`).
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let is_fn = matches!(node, syn::Item::Fn(_));
        let holds = matches!(
            node,
            syn::Item::Mod(_) | syn::Item::Impl(_) | syn::Item::Trait(_)
        );
        let opens = holds && has_foreign_attribute(item_attrs(node));
        let under_macro = self.under_macro;
        self.under_macro |= opens;
        self.scoped(item_attrs(node), is_fn, |c| syn::visit::visit_item(c, node));
        self.under_macro = under_macro;
    }

    /// The functions a block declares are called by their own key.
    fn visit_block(&mut self, node: &'ast syn::Block) {
        let declared = block_functions(node).into_values().flatten();
        self.block_fns.extend(declared);
        syn::visit::visit_block(self, node);
    }

    /// An inline module is no crate root: a `fn main` in it is no entry point.
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let nested = std::mem::replace(&mut self.nested, true);
        syn::visit::visit_item_mod(self, node);
        self.nested = nested;
    }

    /// Associated items do not pass through `visit_item`, so the same scoping
    /// happens at their own dispatch — a `#[cfg(test)]` associated const or
    /// type carries references just as a free one does.
    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let is_fn = matches!(node, syn::ImplItem::Fn(_));
        self.scoped(impl_item_attrs(node), is_fn, |c| {
            syn::visit::visit_impl_item(c, node)
        });
    }

    /// A trait item is test code by `cfg(test)` only, never by `#[test]`.
    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        self.scoped(trait_item_attrs(node), false, |c| {
            syn::visit::visit_trait_item(c, node)
        });
    }

    /// A statement, field or variant only a test build has holds test code
    /// (a function in its block, array length or discriminant), as the IOSP
    /// analysis reads it (`iosp/nested.rs`). An item statement is decided by
    /// its own visit.
    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        let attrs = match node {
            syn::Stmt::Item(_) => &[][..],
            other => stmt_attrs(other),
        };
        self.scoped(attrs, false, |c| syn::visit::visit_stmt(c, node));
    }

    fn visit_field(&mut self, node: &'ast syn::Field) {
        self.scoped(&node.attrs, false, |c| syn::visit::visit_field(c, node));
    }

    fn visit_variant(&mut self, node: &'ast syn::Variant) {
        self.scoped(&node.attrs, false, |c| syn::visit::visit_variant(c, node));
    }

    fn visit_arm(&mut self, node: &'ast syn::Arm) {
        self.scoped(&node.attrs, false, |c| syn::visit::visit_arm(c, node));
    }

    fn visit_expr(&mut self, node: &'ast syn::Expr) {
        self.scoped(expr_attrs(node), false, |c| syn::visit::visit_expr(c, node));
    }
}
