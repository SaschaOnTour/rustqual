//! The attributes of the shapes the pruner asks: to read, or to resolve.

use super::super::item_shape::{item_attrs, stmt_attrs};

/// Operation: shape lookup.
pub(super) fn fn_arg_attrs(arg: &syn::FnArg) -> &[syn::Attribute] {
    match arg {
        syn::FnArg::Receiver(receiver) => &receiver.attrs,
        syn::FnArg::Typed(typed) => &typed.attrs,
    }
}

/// The attributes of an item, to resolve; `None` for a shape syn does not
/// know (`Item` is non-exhaustive).
/// Operation: shape lookup table, no own calls.
pub(super) fn item_attrs_mut(item: &mut syn::Item) -> Option<&mut Vec<syn::Attribute>> {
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
        pub(super) fn $name(item: &mut syn::$kind) -> Option<&mut Vec<syn::Attribute>> {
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
pub(super) fn statement_attrs(stmt: &syn::Stmt) -> &[syn::Attribute] {
    match stmt {
        syn::Stmt::Item(item) => item_attrs(item),
        stmt => stmt_attrs(stmt),
    }
}
