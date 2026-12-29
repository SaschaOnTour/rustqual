//! The functions the workspace declares, with what decides whether one is
//! judged: test code, a lint level, an export, its kind of call.

use syn::visit::Visit;

use super::allow_scope::{is_export_root, AllowScope, DeadCodeLevel};
use super::inherited_allow::InheritedLevels;
use super::{has_cfg_test, has_test_attr, is_test_scope, qualify_name};
use crate::adapters::shared::declared_function::{CallForm, DeclaredFunction};
use crate::adapters::shared::file_visitor::FileVisitor;
use crate::adapters::shared::item_shape::{impl_item_attrs, item_attrs, trait_item_attrs};

/// AST visitor that collects all declared function/method names with metadata.
pub(crate) struct DeclaredFnCollector {
    pub(crate) file: String,
    pub(crate) functions: Vec<DeclaredFunction>,
    in_test: bool,
    parent_type: Option<String>,
    is_trait_impl: bool,
    /// In an `impl` block whose attribute exports its methods.
    exported: bool,
    allow: AllowScope,
    /// The `dead_code` level each file arrives with, from the module that
    /// declares it — a lint level does not stop at a file boundary.
    inherited: InheritedLevels,
}

impl DeclaredFnCollector {
    pub(crate) fn new(inherited: InheritedLevels) -> Self {
        Self {
            file: String::new(),
            functions: Vec::new(),
            in_test: false,
            parent_type: None,
            is_trait_impl: false,
            exported: false,
            allow: AllowScope::default(),
            inherited,
        }
    }
}

impl FileVisitor for DeclaredFnCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.in_test = false;
        let inherited = self
            .inherited
            .get(file_path)
            .copied()
            .unwrap_or(DeadCodeLevel::Report);
        self.allow = AllowScope::with_baseline(inherited);
        self.parent_type = None;
        self.is_trait_impl = false;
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
        walk(self);
        self.parent_type = parent;
        self.is_trait_impl = is_trait_impl;
        self.exported = exported;
    }
}

impl<'ast> Visit<'ast> for DeclaredFnCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let name = node.sig.ident.to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            is_main: name == "main",
            is_test: self.in_test || has_test_attr(&node.attrs) || has_cfg_test(&node.attrs),
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self.allow.covers(&node.attrs),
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
                self.parent_type = Some(seg.ident.to_string());
            }
        }

        syn::visit::visit_item_impl(self, node);

        self.parent_type = prev_parent;
        self.is_trait_impl = prev_is_trait;
        self.exported = prev_exported;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let name = node.sig.ident.to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            is_test: self.in_test || has_test_attr(&node.attrs) || has_cfg_test(&node.attrs),
            is_trait_impl: self.is_trait_impl,
            call_form: CallForm::of_item(&node.sig),
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self.allow.covers(&node.attrs) || self.exported,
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
            let name = node.sig.ident.to_string();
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
    /// what is declared inside it.
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let attrs = item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        let is_fn = matches!(node, syn::Item::Fn(_));
        self.in_test = prev_in_test || is_test_scope(attrs, is_fn);
        syn::visit::visit_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }

    /// Associated items do not pass through `visit_item`, so the same scoping
    /// happens at their own dispatch — a `#[cfg(test)]` associated const or
    /// type carries references just as a free one does.
    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let attrs = impl_item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        let is_fn = matches!(node, syn::ImplItem::Fn(_));
        self.in_test = prev_in_test || is_test_scope(attrs, is_fn);
        syn::visit::visit_impl_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let attrs = trait_item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        self.in_test = prev_in_test || has_cfg_test(attrs);
        syn::visit::visit_trait_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }
}
