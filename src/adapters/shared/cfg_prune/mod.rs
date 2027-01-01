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
//!
//! A function with the built-in `#[test]` (also `r#test`, its prelude path,
//! or what a `cfg_attr` adds) is there with `test` only: a build without the
//! harness drops it. What a macro is handed is left as it is:
//! whether a `cfg` there takes anything out is the macro's business (one may
//! consume the attribute itself), so a call there still counts.
//!
//! The text stays as it was. Where each node taken out stood is returned
//! (`AbsentCode`), and a reader of the text (the index's open places) leaves
//! those places out.

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit_mut::{self, VisitMut};

use super::cfg_formula::{Formula, TEST};
use super::cfg_test::{cfg_attr_parts, present};
use super::cfg_test_files::{mount_conditions, ChildPathResolver};
use super::crate_roots::CrateRoots;
mod absent;
mod resolve;
mod shapes;

pub(crate) use absent::{AbsentCode, Extent};

use absent::extent_of;
use resolve::resolve;
use shapes::{
    fn_arg_attrs, impl_item_attrs_mut, item_attrs_mut, statement_attrs, trait_item_attrs_mut,
};

use super::item_shape::{
    expr_attrs, foreign_item_attrs, generic_param_attrs, impl_item_attrs, item_attrs, pat_attrs,
    trait_item_attrs,
};

/// Take out what no build has, in every file, each in the builds the module
/// tree compiles it in (a file only test builds mount: with `test`; one only
/// a `mod` no build has mounts: none); where it stood.
/// Operation: one walk for the builds, one per file, own calls in closures.
pub(crate) fn prune_absent_code(
    parsed: &mut [(String, String, syn::File)],
    roots: &CrateRoots,
) -> AbsentCode {
    let presence: Vec<Formula> = {
        let refs: Vec<(&str, &syn::File)> =
            parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
        let resolver = ChildPathResolver::from_parsed(&refs, roots);
        let conditions = mount_conditions(&refs, &resolver, roots);
        let of = |(path, _): &(&str, &syn::File)| conditions.of_file(path).present;
        refs.iter().map(of).collect()
    };
    let mut absent = AbsentCode::default();
    parsed
        .iter_mut()
        .zip(presence)
        .for_each(|((path, _, file), present)| {
            let mut pruner = Pruner {
                present,
                removed: Vec::new(),
            };
            pruner.visit_file_mut(file);
            if !pruner.removed.is_empty() {
                absent.add(path, pruner.removed);
            }
        });
    absent
}

/// The walk: the presence of the node it is in, and where what it took out
/// stood.
struct Pruner {
    present: Formula,
    removed: Vec<Extent>,
}

/// When a node with `attrs` is there: its `cfg`s, and `test` where it has
/// the built-in `#[test]`, which a build without the harness drops.
/// Operation: fold, own call in the closure.
fn presence_of(attrs: &[syn::Attribute]) -> Formula {
    let under = |attr: &syn::Attribute| harness_under(&attr.meta);
    let harness = attrs.iter().map(under).fold(Formula::False, Formula::or);
    present(attrs).and(harness.not().or(Formula::atom(TEST)))
}

// qual:recursive
/// Where `meta` gives its node the built-in `#[test]`: always for the
/// attribute itself, under its condition for a `cfg_attr` that adds it.
/// Operation: path check, the added attributes by recursion.
fn harness_under(meta: &syn::Meta) -> Formula {
    if is_builtin_test(meta.path()) {
        return Formula::True;
    }
    let Some((condition, added)) = cfg_attr_parts(meta) else {
        return Formula::False;
    };
    let added = added.iter().map(harness_under);
    condition.and(added.fold(Formula::False, Formula::or))
}

/// Whether `path` names the built-in `#[test]`: `test` (also `r#test`) or
/// its path through the prelude (`core::prelude::v1::test`).
/// Operation: segment comparison.
fn is_builtin_test(path: &syn::Path) -> bool {
    use syn::ext::IdentExt;
    let names: Vec<String> = path
        .segments
        .iter()
        .map(|s| s.ident.unraw().to_string())
        .collect();
    match names.as_slice() {
        [test] => test == TEST,
        [root, prelude, _, test] => {
            matches!(root.as_str(), "core" | "std") && prelude == "prelude" && test == TEST
        }
        _ => false,
    }
}

impl Pruner {
    /// The presence inside a node with `attrs`, its `cfg_attr`s resolved
    /// against it; the presence around, to put back.
    /// Operation: one conjunction, own call in the closure.
    fn enter(&mut self, attrs: &mut Vec<syn::Attribute>) -> Formula {
        let inside = self.present.clone().and(presence_of(attrs));
        let first = attrs.first().map(Spanned::span);
        let given = attrs
            .iter()
            .any(|a| harness_under(&a.meta) != Formula::False);
        resolve(attrs, &inside);
        // A `cfg_attr` that gave `#[test]` where there is no `test` leaves an
        // ordinary function there only with `test`: say so, for every reader.
        let without_test = |f: &Formula| f.clone().and(Formula::atom(TEST).not()).can_hold();
        let only_tests = !without_test(&inside) && without_test(&self.present);
        let kept = attrs.iter().any(|a| is_builtin_test(a.path()));
        if let Some(span) = first.filter(|_| given && only_tests && !kept) {
            attrs.push(syn::parse_quote_spanned!(span=> #[cfg(test)]));
        }
        std::mem::replace(&mut self.present, inside)
    }

    /// The presence inside a node with `attrs`, which are left as they are.
    /// Operation: one conjunction.
    fn enter_reading(&mut self, attrs: &[syn::Attribute]) -> Formula {
        let inside = self.present.clone().and(presence_of(attrs));
        std::mem::replace(&mut self.present, inside)
    }

    /// Whether `node`, with `attrs`, may be there, here; where it stood if
    /// not.
    /// Operation: one question, own call for the place.
    fn keeps(&mut self, node: &impl Spanned, attrs: &[syn::Attribute]) -> bool {
        let keeps = attrs.is_empty() || self.present.clone().and(presence_of(attrs)).can_hold();
        if !keeps {
            self.removed.push(extent_of(node));
        }
        keeps
    }

    /// `punctuated` without what no build has.
    /// Operation: filter, own call in the closure.
    fn kept<T: Spanned, P: Default>(
        &mut self,
        punctuated: &mut Punctuated<T, P>,
        attrs: impl Fn(&T) -> &[syn::Attribute],
    ) {
        let all = std::mem::take(punctuated);
        *punctuated = all
            .into_iter()
            .filter(|node| self.keeps(node, attrs(node)))
            .collect();
    }
}

impl VisitMut for Pruner {
    fn visit_file_mut(&mut self, node: &mut syn::File) {
        let around = self.enter(&mut node.attrs);
        // Below, a node without attributes is where its parent is, which
        // was kept; the file has no parent to have been asked.
        if self.present.never_holds() {
            let gone = node.items.iter().map(extent_of);
            self.removed.extend(gone);
            node.items.clear();
        }
        node.items.retain(|item| self.keeps(item, item_attrs(item)));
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
            items.retain(|item| self.keeps(item, item_attrs(item)));
        }
        visit_mut::visit_item_mod_mut(self, node);
    }

    fn visit_item_impl_mut(&mut self, node: &mut syn::ItemImpl) {
        node.items
            .retain(|item| self.keeps(item, impl_item_attrs(item)));
        visit_mut::visit_item_impl_mut(self, node);
    }

    fn visit_item_trait_mut(&mut self, node: &mut syn::ItemTrait) {
        node.items
            .retain(|item| self.keeps(item, trait_item_attrs(item)));
        visit_mut::visit_item_trait_mut(self, node);
    }

    fn visit_item_foreign_mod_mut(&mut self, node: &mut syn::ItemForeignMod) {
        node.items
            .retain(|item| self.keeps(item, foreign_item_attrs(item)));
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
        node.stmts
            .retain(|stmt| self.keeps(stmt, statement_attrs(stmt)));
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
        node.arms.retain(|arm| self.keeps(arm, &arm.attrs));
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
