//! Collecting the declarations DRY-006 judges: types proper (`struct`, `enum`,
//! `union`, `type`) plus `const` and `static`.
//!
//! Traits are deliberately absent. Every `impl Trait for X` names the trait, so
//! a trait with a single implementation would always look used — the check
//! would carry the full false-finding risk without the value. Functions belong
//! to DRY-002, and associated items (`impl Foo { const MAX … }`) are reachable
//! only through their type, which this check already judges.

use syn::visit::Visit;

use super::allow_scope::{AllowScope, DeclarationScope};
use super::declared_fields::{DeclaredFields, OwnerType};
use super::has_cfg_test;
use super::inherited_allow::InheritedLevels;
use crate::adapters::shared::declared_type::{DeclaredType, TypeItemKind};
use crate::adapters::shared::file_visitor::FileVisitor;
use crate::adapters::shared::item_shape::{
    expr_attrs, impl_item_attrs, item_attrs, stmt_attrs, trait_item_attrs,
};
use crate::adapters::shared::use_tree::leaves;

/// AST visitor collecting type and constant declarations with their metadata.
pub(crate) struct DeclaredTypeCollector {
    pub(crate) file: String,
    pub(crate) types: Vec<DeclaredType>,
    pub(crate) fields: DeclaredFields,
    in_test: bool,
    allow: AllowScope,
    /// The `dead_code` level each file arrives with, from the module that
    /// declares it — a lint level does not stop at a file boundary.
    inherited: InheritedLevels,
    /// The files that are test code as a whole (`cfg_test_files`).
    test_files: std::collections::HashSet<String>,
}

impl DeclaredTypeCollector {
    pub(crate) fn new(
        inherited: InheritedLevels,
        test_files: &std::collections::HashSet<String>,
    ) -> Self {
        Self {
            test_files: test_files.clone(),
            file: String::new(),
            types: Vec::new(),
            fields: DeclaredFields::default(),
            in_test: false,
            allow: AllowScope::default(),
            inherited,
        }
    }

    /// Record one declaration.
    /// Operation: struct construction, no own calls.
    fn record(&mut self, name: &syn::Ident, kind: TypeItemKind, attrs: &[syn::Attribute]) {
        self.types.push(DeclaredType {
            name: syn::ext::IdentExt::unraw(name).to_string(),
            kind,
            file: self.file.clone(),
            line: name.span().start().line,
            column: name.span().start().column,
            is_test: self.in_test || has_cfg_test(attrs),
            dead_code_exempt: self
                .allow
                .covers(attrs, self.in_test || has_cfg_test(attrs)),
            is_api: false,
            is_test_helper: false,
        });
    }

    /// Record the fields of a struct or of a variant. The scope of the type's own
    /// attributes is already entered.
    /// Operation: struct construction, own calls in closures.
    fn record_fields(
        &mut self,
        (ident, attrs): (&syn::Ident, &[syn::Attribute]),
        variant: Option<&syn::Variant>,
        fields: &syn::Fields,
    ) {
        let of_variant = variant.map_or(&[][..], |v| v.attrs.as_slice());
        let in_test = self.in_test;
        let is_exempt = |attrs: &[syn::Attribute]| {
            let attrs = [of_variant, attrs].concat();
            self.allow.covers(&attrs, in_test || has_cfg_test(&attrs))
        };
        let ty = OwnerType {
            file: &self.file,
            ident,
            attrs,
            is_test: self.in_test,
        };
        let mut add = |fields| self.fields.add(&ty, variant, fields, is_exempt);
        add(fields);
    }
}

impl FileVisitor for DeclaredTypeCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.in_test = self.test_files.contains(file_path);
        let inherited = self
            .inherited
            .get(file_path)
            .cloned()
            .unwrap_or_else(crate::adapters::shared::mount_conditions::Arrival::everywhere);
        self.allow = AllowScope::with_baseline(inherited);
    }
}

impl<'ast> Visit<'ast> for DeclaredTypeCollector {
    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.record(&node.ident, TypeItemKind::Struct, &node.attrs);
        self.record_fields((&node.ident, &node.attrs), None, &node.fields);
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.record(&node.ident, TypeItemKind::Enum, &node.attrs);
        for variant in &node.variants {
            self.record_fields((&node.ident, &node.attrs), Some(variant), &variant.fields);
        }
    }

    fn visit_item_union(&mut self, node: &'ast syn::ItemUnion) {
        self.record(&node.ident, TypeItemKind::Union, &node.attrs);
    }

    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.record(&node.ident, TypeItemKind::TypeAlias, &node.attrs);
        self.fields.add_alias(node);
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.fields.add_renames(leaves(&node.tree).renames);
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        self.record(&node.ident, TypeItemKind::Const, &node.attrs);
    }

    fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
        self.record(&node.ident, TypeItemKind::Static, &node.attrs);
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
        let is_fn = matches!(node, syn::Item::Fn(_));
        self.scoped(item_attrs(node), is_fn, |c| syn::visit::visit_item(c, node));
    }

    /// Associated items do not pass through `visit_item`, so the same scoping
    /// happens at their own dispatch — a `#[cfg(test)]` associated const or
    /// type carries references just as a free one does.
    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let is_fn = matches!(node, syn::ImplItem::Fn(_));
        let walk = |c: &mut Self| syn::visit::visit_impl_item(c, node);
        self.scoped(impl_item_attrs(node), is_fn, walk);
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let walk = |c: &mut Self| syn::visit::visit_trait_item(c, node);
        self.scoped(trait_item_attrs(node), false, walk);
    }

    /// A statement, expression or arm only a test build has holds test code,
    /// as the function declarations read it (`declared_functions`): a type
    /// a `#[cfg(test)] { … }` block declares is a test's. An item statement
    /// is decided by its own visit.
    fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
        let attrs = match node {
            syn::Stmt::Item(_) => &[][..],
            other => stmt_attrs(other),
        };
        self.scoped(attrs, false, |c| syn::visit::visit_stmt(c, node));
    }

    fn visit_expr(&mut self, node: &'ast syn::Expr) {
        self.scoped(expr_attrs(node), false, |c| syn::visit::visit_expr(c, node));
    }

    fn visit_arm(&mut self, node: &'ast syn::Arm) {
        self.scoped(&node.attrs, false, |c| syn::visit::visit_arm(c, node));
    }
}

impl DeclarationScope for DeclaredTypeCollector {
    /// Operation: two borrows.
    fn scope(&mut self) -> (&mut bool, &mut AllowScope) {
        (&mut self.in_test, &mut self.allow)
    }
}
