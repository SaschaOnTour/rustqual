//! Shared attribute helpers for recognising test code.
//!
//! Every analyzer that distinguishes test code from production code needs
//! the same pair of predicates over `syn::Attribute`. Hosting them here
//! keeps the rule simple (no cross-analyzer imports) and the semantics
//! uniform across IOSP, DRY, TQ, Structural, and Architecture.

use syn::punctuated::Punctuated;
use syn::Token;

/// True if `attrs` contains a `cfg` that only a test build can satisfy:
/// `#[cfg(test)]`, `#[cfg(all(test, feature = "x"))]`. Not `any(test, …)`,
/// which other builds satisfy too.
/// Operation: attribute inspection logic, own call in the closure.
pub fn has_cfg_test(attrs: &[syn::Attribute]) -> bool {
    let needs_test = |predicate| requires_test(&predicate);
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg") && attr.parse_args::<syn::Meta>().is_ok_and(needs_test)
    })
}

// qual:recursive
/// Whether a `cfg` predicate holds in test builds only. `not(…)` never counts:
/// what it would take to turn it into `test` nobody writes.
/// Operation: predicate dispatch, recursion over its operands.
fn requires_test(predicate: &syn::Meta) -> bool {
    let operands = |list: &syn::MetaList| {
        list.parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated)
            .unwrap_or_default()
    };
    match predicate {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) if list.path.is_ident("all") => {
            operands(list).iter().any(requires_test)
        }
        syn::Meta::List(list) if list.path.is_ident("any") => {
            let alternatives = operands(list);
            !alternatives.is_empty() && alternatives.iter().all(requires_test)
        }
        _ => false,
    }
}

/// What `attr` puts on its item: itself, or everything a `cfg_attr` would add —
/// never its condition. Each with whether only a test build gets it.
/// Operation: worklist over nested `cfg_attr`s, own call in the closure.
pub(crate) fn applied_metas(attr: &syn::Attribute) -> Vec<(syn::Meta, bool)> {
    let needs_test = |predicate| requires_test(&predicate);
    let mut applied = Vec::new();
    let mut open = vec![(attr.meta.clone(), false)];
    while let Some((meta, in_test)) = open.pop() {
        match &meta {
            syn::Meta::List(list) if list.path.is_ident("cfg_attr") => {
                let parts = list
                    .parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated)
                    .unwrap_or_default();
                let mut parts = parts.into_iter();
                let needs_test = parts.next().is_some_and(needs_test);
                let in_test = in_test || needs_test;
                open.extend(parts.map(|part| (part, in_test)));
            }
            _ => applied.push((meta, in_test)),
        }
    }
    applied
}

/// True if `attrs` contains a test-entry-point attribute.
///
/// Recognises the bare `#[test]` plus the common framework variants:
/// any attribute whose path ends in `test` (`#[tokio::test]`,
/// `#[async_std::test]`, `#[googletest::test]`, …) and the renamed
/// macros `#[rstest]`, `#[test_case]` and `#[quickcheck]`. Matching on
/// the last path segment keeps both bare and fully-qualified forms
/// (`#[rstest::rstest]`) in scope without an exhaustive crate list.
/// Operation: attribute inspection logic, no own calls.
pub fn has_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().segments.last().is_some_and(|seg| {
            seg.ident == "test"
                || seg.ident == "rstest"
                || seg.ident == "test_case"
                || seg.ident == "quickcheck"
        })
    })
}
