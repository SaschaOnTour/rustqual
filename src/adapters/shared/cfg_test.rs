//! Shared attribute helpers for recognising test code.
//!
//! Every analyzer that distinguishes test code from production code needs
//! the same pair of predicates over `syn::Attribute`. Hosting them here
//! keeps the rule simple (no cross-analyzer imports) and the semantics
//! uniform across IOSP, DRY, TQ, Structural, and Architecture.

use syn::parse::ParseStream;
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
                let parts = list.parse_args_with(cfg_attr_parts);
                let (condition, added) = parts.unwrap_or_default();
                let in_test = in_test || condition.is_some_and(needs_test);
                open.extend(added.into_iter().map(|meta| (meta, in_test)));
            }
            _ => applied.push((meta, in_test)),
        }
    }
    applied
}

/// The arguments of a `cfg_attr`: its condition, unless that is `true`, and the
/// attributes it adds, none after `false`.
/// Operation: sequential parse, no own calls.
fn cfg_attr_parts(input: ParseStream<'_>) -> syn::Result<(Option<syn::Meta>, Vec<syn::Meta>)> {
    let literal: Option<syn::LitBool> = input.parse()?;
    let condition = match literal {
        Some(_) => None,
        None => Some(input.parse()?),
    };
    input.parse::<Token![,]>()?;
    let added = Punctuated::<syn::Meta, Token![,]>::parse_terminated(input)?;
    let applies = literal.is_none_or(|literal| literal.value);
    let added = added.into_iter().filter(|_| applies).collect();
    Ok((condition, added))
}

/// The attributes that make a function a test.
const TEST_ATTRIBUTES: [&str; 9] = [
    "test",
    "gtest",
    "rstest",
    "test_case",
    "test_matrix",
    "quickcheck",
    "proptest",
    "property_test",
    "wasm_bindgen_test",
];

/// The attributes the compiler defines that neither call a function nor
/// write code that does, by the first segment of their path.
const INERT_ATTRIBUTES: [&str; 29] = [
    "allow",
    "warn",
    "deny",
    "forbid",
    "expect",
    "cfg",
    "doc",
    "inline",
    "cold",
    "track_caller",
    "must_use",
    "deprecated",
    "should_panic",
    "ignore",
    "automatically_derived",
    "no_mangle",
    "export_name",
    "link_section",
    "used",
    "unsafe",
    "target_feature",
    "optimize",
    "coverage",
    "instruction_set",
    "rustfmt",
    "clippy",
    "diagnostic",
    "path",
    "macro_use",
];

/// Whether `attrs` hold an attribute the compiler does not define, behind a
/// `cfg_attr` too: an attribute macro, which may call the function or write
/// code that does (`#[maybe_tokio_test]` after `use tokio::test as
/// maybe_tokio_test`, rstest_reuse's `#[apply(template)]`), unseen.
/// Operation: attribute inspection, own call in the closure.
pub(crate) fn has_foreign_attribute(attrs: &[syn::Attribute]) -> bool {
    let is_foreign = |meta: &syn::Meta| {
        let first = meta.path().segments.first();
        let first = first.map(|segment| segment.ident.to_string());
        !first.is_some_and(|first| INERT_ATTRIBUTES.contains(&first.as_str()))
    };
    let metas = attrs.iter().flat_map(applied_metas);
    metas.map(|(meta, _)| meta).any(|meta| is_foreign(&meta))
}

/// True if `attrs` contains a test-entry-point attribute.
///
/// Recognises the bare `#[test]` plus the common framework variants:
/// any attribute whose path ends in `test` (`#[tokio::test]`,
/// `#[async_std::test]`, `#[googletest::test]`, …) and the renamed
/// macros in `TEST_ATTRIBUTES`. Matching on the last path segment keeps both
/// bare and fully-qualified forms (`#[rstest::rstest]`) in scope without an
/// exhaustive crate list.
/// Behind a `cfg_attr` they count too: some build runs the test.
/// Operation: attribute inspection logic, own call in the closure.
pub fn has_test_attr(attrs: &[syn::Attribute]) -> bool {
    let is_test = |path: &syn::Path| {
        let last = path.segments.last();
        last.is_some_and(|last| TEST_ATTRIBUTES.iter().any(|name| last.ident == name))
    };
    let applies_test = |attr: &syn::Attribute| {
        let applied = applied_metas(attr);
        applied.iter().any(|(meta, _)| is_test(meta.path()))
    };
    attrs.iter().any(|attr| {
        is_test(attr.path()) || (attr.path().is_ident("cfg_attr") && applies_test(attr))
    })
}

/// Whether an item with these attributes is test code, and all that is in it. The
/// `#[test]` family counts on a function only: on a type `#[proptest(…)]` is what
/// `#[derive(Arbitrary)]` reads there.
/// Operation: two attribute checks, own calls in closures.
pub(crate) fn is_test_scope(attrs: &[syn::Attribute], is_fn: bool) -> bool {
    let is_test = || has_test_attr(attrs);
    let is_cfg_test = || has_cfg_test(attrs);
    is_cfg_test() || (is_fn && is_test())
}
