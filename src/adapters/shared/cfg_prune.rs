//! What no build has, taken out before any dimension looks.
//!
//! rustc strips a node whose `cfg` no build satisfies before it checks
//! anything, so code there calls nothing, uses nothing, is no test and is
//! never dead. This pass does the same on the parsed trees: every item, impl,
//! trait and foreign item, statement, match arm, field, variant, field value,
//! array, tuple and call argument, parameter and generic parameter whose
//! presence — its own `cfg`s and those of everything around it, the file's
//! included — can hold in no build is removed. A file that is present in no
//! build loses all its items.
//!
//! On every item, field, variant, statement and arm that stays, a
//! `cfg_attr` is resolved against that presence: one whose condition cannot
//! hold there is dropped, one whose condition always holds there is replaced
//! by what it adds. So `#[cfg(not(test))] #[cfg_attr(test, test)] fn f()` is
//! an ordinary function and `#[cfg(feature = "x")] #[cfg_attr(feature = "x",
//! allow(dead_code))]` a plain `allow`, for every reader after this pass.

use syn::punctuated::Punctuated;
use syn::visit_mut::{self, VisitMut};

use super::cfg_formula::Formula;
use super::cfg_test::{cfg_attr_parts, present};
use super::cfg_test_files::{mount_conditions, ChildPathResolver};
use super::crate_roots::CrateRoots;
use super::item_shape::{
    expr_attrs, foreign_item_attrs, generic_param_attrs, impl_item_attrs, item_attrs, pat_attrs,
    stmt_attrs, trait_item_attrs,
};

/// Take out what no build has, in every file, each in the builds the module
/// tree compiles it in (a file only test builds mount: with `test`; one only
/// a `mod` no build has mounts: none).
/// Operation: one walk for the builds, one per file, own calls in closures.
pub(crate) fn prune_absent_code(parsed: &mut [(String, String, syn::File)], roots: &CrateRoots) {
    let presence: Vec<Formula> = {
        let refs: Vec<(&str, &syn::File)> =
            parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
        let resolver = ChildPathResolver::from_parsed(&refs, roots);
        let conditions = mount_conditions(&refs, &resolver, roots);
        let of = |(path, _): &(&str, &syn::File)| conditions.of_file(path).present;
        refs.iter().map(of).collect()
    };
    parsed
        .iter_mut()
        .zip(presence)
        .for_each(|((_, _, file), present)| {
            let mut pruner = Pruner { present };
            pruner.visit_file_mut(file);
        });
}

/// The walk: the presence of the node it is in.
struct Pruner {
    present: Formula,
}

impl Pruner {
    /// The presence inside a node with `attrs`, its `cfg_attr`s resolved
    /// against it; the presence around, to put back.
    /// Operation: one conjunction, own call in the closure.
    fn enter(&mut self, attrs: &mut Vec<syn::Attribute>) -> Formula {
        let inside = self.present.clone().and(present(attrs));
        resolve(attrs, &inside);
        std::mem::replace(&mut self.present, inside)
    }

    /// The presence inside a node with `attrs`, which are left as they are.
    /// Operation: one conjunction.
    fn enter_reading(&mut self, attrs: &[syn::Attribute]) -> Formula {
        let inside = self.present.clone().and(present(attrs));
        std::mem::replace(&mut self.present, inside)
    }

    /// Whether a node with `attrs` may be there, here.
    /// Operation: one question.
    fn keeps(&self, attrs: &[syn::Attribute]) -> bool {
        attrs.is_empty() || self.present.clone().and(present(attrs)).can_hold()
    }

    /// `punctuated` without what no build has.
    /// Operation: filter, own call in the closure.
    fn kept<T, P: Default>(
        &self,
        punctuated: &mut Punctuated<T, P>,
        attrs: impl Fn(&T) -> &[syn::Attribute],
    ) {
        let all = std::mem::take(punctuated);
        *punctuated = all
            .into_iter()
            .filter(|node| self.keeps(attrs(node)))
            .collect();
    }
}

/// `attrs` with each `cfg_attr` resolved against `presence`.
/// Operation: rebuild the list, own call in the closure.
fn resolve(attrs: &mut Vec<syn::Attribute>, presence: &Formula) {
    let all = std::mem::take(attrs);
    *attrs = all
        .into_iter()
        .flat_map(|a| resolved(a, presence))
        .collect();
}

// qual:recursive
/// One attribute against `presence`: a `cfg_attr` that cannot apply there is
/// gone, one that always does is what it adds (those resolved in turn);
/// anything else stays.
/// Operation: two questions, the added attributes by recursion.
fn resolved(attr: syn::Attribute, presence: &Formula) -> Vec<syn::Attribute> {
    let Some((condition, added)) = cfg_attr_parts(&attr.meta) else {
        return vec![attr];
    };
    if presence.clone().and(condition.clone()).never_holds() {
        return Vec::new();
    }
    if !presence.clone().and(condition.not()).never_holds() {
        return vec![attr];
    }
    let as_attribute = |meta: syn::Meta| syn::Attribute {
        meta,
        ..attr.clone()
    };
    let added = added.into_iter().map(as_attribute);
    added.flat_map(|a| resolved(a, presence)).collect()
}

impl VisitMut for Pruner {
    fn visit_file_mut(&mut self, node: &mut syn::File) {
        let around = self.enter(&mut node.attrs);
        // Below, a node without attributes is where its parent is, which
        // was kept; the file has no parent to have been asked.
        if self.present.never_holds() {
            node.items.clear();
        }
        node.items.retain(|item| self.keeps(item_attrs(item)));
        visit_mut::visit_file_mut(self, node);
        self.present = around;
    }

    fn visit_item_mut(&mut self, node: &mut syn::Item) {
        let around = match item_attrs_mut(node) {
            Some(attrs) => self.enter(attrs),
            None => self.present.clone(),
        };
        visit_mut::visit_item_mut(self, node);
        self.present = around;
    }

    fn visit_item_mod_mut(&mut self, node: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut node.content {
            items.retain(|item| self.keeps(item_attrs(item)));
        }
        visit_mut::visit_item_mod_mut(self, node);
    }

    fn visit_item_impl_mut(&mut self, node: &mut syn::ItemImpl) {
        node.items.retain(|item| self.keeps(impl_item_attrs(item)));
        visit_mut::visit_item_impl_mut(self, node);
    }

    fn visit_item_trait_mut(&mut self, node: &mut syn::ItemTrait) {
        node.items.retain(|item| self.keeps(trait_item_attrs(item)));
        visit_mut::visit_item_trait_mut(self, node);
    }

    fn visit_item_foreign_mod_mut(&mut self, node: &mut syn::ItemForeignMod) {
        node.items
            .retain(|item| self.keeps(foreign_item_attrs(item)));
        visit_mut::visit_item_foreign_mod_mut(self, node);
    }

    fn visit_item_enum_mut(&mut self, node: &mut syn::ItemEnum) {
        self.kept(&mut node.variants, |variant| &variant.attrs);
        visit_mut::visit_item_enum_mut(self, node);
    }

    fn visit_impl_item_mut(&mut self, node: &mut syn::ImplItem) {
        let around = match impl_item_attrs_mut(node) {
            Some(attrs) => self.enter(attrs),
            None => self.present.clone(),
        };
        visit_mut::visit_impl_item_mut(self, node);
        self.present = around;
    }

    fn visit_trait_item_mut(&mut self, node: &mut syn::TraitItem) {
        let around = match trait_item_attrs_mut(node) {
            Some(attrs) => self.enter(attrs),
            None => self.present.clone(),
        };
        visit_mut::visit_trait_item_mut(self, node);
        self.present = around;
    }

    fn visit_foreign_item_mut(&mut self, node: &mut syn::ForeignItem) {
        let around = self.enter_reading(foreign_item_attrs(node));
        visit_mut::visit_foreign_item_mut(self, node);
        self.present = around;
    }

    fn visit_fields_named_mut(&mut self, node: &mut syn::FieldsNamed) {
        self.kept(&mut node.named, |field| &field.attrs);
        visit_mut::visit_fields_named_mut(self, node);
    }

    fn visit_fields_unnamed_mut(&mut self, node: &mut syn::FieldsUnnamed) {
        self.kept(&mut node.unnamed, |field| &field.attrs);
        visit_mut::visit_fields_unnamed_mut(self, node);
    }

    fn visit_field_mut(&mut self, node: &mut syn::Field) {
        let around = self.enter(&mut node.attrs);
        visit_mut::visit_field_mut(self, node);
        self.present = around;
    }

    fn visit_variant_mut(&mut self, node: &mut syn::Variant) {
        let around = self.enter(&mut node.attrs);
        visit_mut::visit_variant_mut(self, node);
        self.present = around;
    }

    fn visit_block_mut(&mut self, node: &mut syn::Block) {
        node.stmts.retain(|stmt| self.keeps(statement_attrs(stmt)));
        visit_mut::visit_block_mut(self, node);
    }

    fn visit_stmt_mut(&mut self, node: &mut syn::Stmt) {
        let around = match node {
            syn::Stmt::Local(local) => self.enter(&mut local.attrs),
            syn::Stmt::Macro(mac) => self.enter(&mut mac.attrs),
            // An item and an expression enter their own attributes.
            _ => self.present.clone(),
        };
        visit_mut::visit_stmt_mut(self, node);
        self.present = around;
    }

    fn visit_expr_mut(&mut self, node: &mut syn::Expr) {
        let around = self.enter_reading(expr_attrs(node));
        visit_mut::visit_expr_mut(self, node);
        self.present = around;
    }

    fn visit_expr_match_mut(&mut self, node: &mut syn::ExprMatch) {
        node.arms.retain(|arm| self.keeps(&arm.attrs));
        visit_mut::visit_expr_match_mut(self, node);
    }

    fn visit_arm_mut(&mut self, node: &mut syn::Arm) {
        let around = self.enter(&mut node.attrs);
        visit_mut::visit_arm_mut(self, node);
        self.present = around;
    }

    fn visit_expr_struct_mut(&mut self, node: &mut syn::ExprStruct) {
        self.kept(&mut node.fields, |field| &field.attrs);
        visit_mut::visit_expr_struct_mut(self, node);
    }

    fn visit_field_value_mut(&mut self, node: &mut syn::FieldValue) {
        let around = self.enter(&mut node.attrs);
        visit_mut::visit_field_value_mut(self, node);
        self.present = around;
    }

    fn visit_expr_array_mut(&mut self, node: &mut syn::ExprArray) {
        self.kept(&mut node.elems, expr_attrs);
        visit_mut::visit_expr_array_mut(self, node);
    }

    fn visit_expr_tuple_mut(&mut self, node: &mut syn::ExprTuple) {
        self.kept(&mut node.elems, expr_attrs);
        visit_mut::visit_expr_tuple_mut(self, node);
    }

    fn visit_expr_call_mut(&mut self, node: &mut syn::ExprCall) {
        self.kept(&mut node.args, expr_attrs);
        visit_mut::visit_expr_call_mut(self, node);
    }

    fn visit_expr_method_call_mut(&mut self, node: &mut syn::ExprMethodCall) {
        self.kept(&mut node.args, expr_attrs);
        visit_mut::visit_expr_method_call_mut(self, node);
    }

    fn visit_pat_struct_mut(&mut self, node: &mut syn::PatStruct) {
        self.kept(&mut node.fields, |field| &field.attrs);
        visit_mut::visit_pat_struct_mut(self, node);
    }

    fn visit_pat_tuple_mut(&mut self, node: &mut syn::PatTuple) {
        self.kept(&mut node.elems, pat_attrs);
        visit_mut::visit_pat_tuple_mut(self, node);
    }

    fn visit_signature_mut(&mut self, node: &mut syn::Signature) {
        self.kept(&mut node.inputs, fn_arg_attrs);
        visit_mut::visit_signature_mut(self, node);
    }

    fn visit_generics_mut(&mut self, node: &mut syn::Generics) {
        self.kept(&mut node.params, generic_param_attrs);
        visit_mut::visit_generics_mut(self, node);
    }
}

/// Operation: shape lookup.
fn fn_arg_attrs(arg: &syn::FnArg) -> &[syn::Attribute] {
    match arg {
        syn::FnArg::Receiver(receiver) => &receiver.attrs,
        syn::FnArg::Typed(typed) => &typed.attrs,
    }
}

/// The attributes of an item, to resolve; `None` for a shape syn does not
/// know (`Item` is non-exhaustive).
/// Operation: shape lookup table, no own calls.
fn item_attrs_mut(item: &mut syn::Item) -> Option<&mut Vec<syn::Attribute>> {
    Some(match item {
        syn::Item::Const(i) => &mut i.attrs,
        syn::Item::Enum(i) => &mut i.attrs,
        syn::Item::ExternCrate(i) => &mut i.attrs,
        syn::Item::Fn(i) => &mut i.attrs,
        syn::Item::ForeignMod(i) => &mut i.attrs,
        syn::Item::Impl(i) => &mut i.attrs,
        syn::Item::Macro(i) => &mut i.attrs,
        syn::Item::Mod(i) => &mut i.attrs,
        syn::Item::Static(i) => &mut i.attrs,
        syn::Item::Struct(i) => &mut i.attrs,
        syn::Item::Trait(i) => &mut i.attrs,
        syn::Item::TraitAlias(i) => &mut i.attrs,
        syn::Item::Type(i) => &mut i.attrs,
        syn::Item::Union(i) => &mut i.attrs,
        syn::Item::Use(i) => &mut i.attrs,
        _ => return None,
    })
}

/// The attributes of an impl or trait item, to resolve; `None` for a shape
/// syn does not know.
macro_rules! associated_attrs_mut {
    ($name:ident, $kind:ident) => {
        /// Operation: shape lookup table, no own calls.
        fn $name(item: &mut syn::$kind) -> Option<&mut Vec<syn::Attribute>> {
            Some(match item {
                syn::$kind::Const(i) => &mut i.attrs,
                syn::$kind::Fn(i) => &mut i.attrs,
                syn::$kind::Type(i) => &mut i.attrs,
                syn::$kind::Macro(i) => &mut i.attrs,
                _ => return None,
            })
        }
    };
}

associated_attrs_mut!(impl_item_attrs_mut, ImplItem);
associated_attrs_mut!(trait_item_attrs_mut, TraitItem);

/// The attributes that decide whether a statement is there: an item's are
/// its own, not the statement's.
/// Operation: dispatch.
fn statement_attrs(stmt: &syn::Stmt) -> &[syn::Attribute] {
    match stmt {
        syn::Stmt::Item(item) => item_attrs(item),
        stmt => stmt_attrs(stmt),
    }
}
