//! A `cfg_attr` against where its node is: gone, kept, or what it adds.

use super::super::cfg_formula::Formula;
use super::super::cfg_test::cfg_attr_parts;

/// `attrs` with each `cfg_attr` resolved against `presence`.
/// Operation: rebuild the list, own call in the closure.
pub(super) fn resolve(attrs: &mut Vec<syn::Attribute>, presence: &Formula) {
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
