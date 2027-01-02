//! Shared attribute helpers for recognising test code.
//!
//! Every analyzer that distinguishes test code from production code needs
//! the same pair of predicates over `syn::Attribute`. Hosting them here
//! keeps the rule simple (no cross-analyzer imports) and the semantics
//! uniform across IOSP, DRY, TQ, Structural, and Architecture.

use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::punctuated::Punctuated;
use syn::Token;

use super::cfg_formula::{condition, predicate, unreadable, Formula, TEST};

/// True if an item with `attrs` is there in test builds only: a `cfg` only
/// a test build satisfies (`#[cfg(test)]`, `#[cfg(all(test, feature =
/// "x"))]`), also behind a `cfg_attr` (`#[cfg_attr(all(), cfg(test))]`,
/// `#[cfg_attr(not(test), cfg(any()))]`). Not `any(test, …)`, which other
/// builds satisfy too.
/// Operation: delegation.
pub fn has_cfg_test(attrs: &[syn::Attribute]) -> bool {
    requires_test(&present(attrs))
}

/// Whether an item with these attributes is in no build at all (`cfg(any())`).
/// Operation: delegation.
pub(crate) fn never_present(attrs: &[syn::Attribute]) -> bool {
    present(attrs).never_holds()
}

/// When an item with these attributes is there: when all of them let it be.
/// Operation: fold over the attributes.
pub(crate) fn present(attrs: &[syn::Attribute]) -> Formula {
    let presence = attrs.iter().map(|attr| presence(&attr.meta));
    presence.fold(Formula::True, Formula::and)
}

// qual:recursive
/// When the item an attribute stands on is there: what a `cfg` says; for a
/// `cfg_attr`, where its condition fails or what it adds says so; always for
/// anything else. A `cfg` that does not parse is an open condition.
/// Operation: attribute dispatch, recursion over what a `cfg_attr` adds.
fn presence(meta: &syn::Meta) -> Formula {
    let is_cfg = meta.path().get_ident().is_some_and(|i| i.unraw() == "cfg");
    if let Some((condition, added)) = cfg_attr_parts(meta) {
        let applied = added.iter().map(presence).fold(Formula::True, Formula::and);
        return condition.not().or(applied);
    }
    match meta {
        syn::Meta::List(list) if is_cfg => list
            .parse_args_with(condition)
            .unwrap_or_else(|_| unreadable(&list.tokens)),
        _ if is_cfg => unreadable(&quote::ToTokens::to_token_stream(meta)),
        _ => Formula::True,
    }
}

/// Whether a condition holds in test builds only: no build without `test`
/// satisfies it, some build with it may.
/// Operation: two questions.
fn requires_test(condition: &Formula) -> bool {
    let test = || Formula::atom(TEST);
    let without = condition.clone().and(test().not());
    without.never_holds() && condition.clone().and(test()).can_hold()
}

/// The condition for a build with `test` or one without.
/// Operation: conversion.
fn build(test: bool) -> Formula {
    let atom = Formula::atom(TEST);
    match test {
        true => atom,
        false => atom.not(),
    }
}

/// What `attr` puts on its item: itself, or everything a `cfg_attr` would add —
/// never its condition, nothing behind one no build satisfies. Each with
/// whether only a test build gets it.
/// Operation: delegation, one map.
pub(crate) fn applied_metas(attr: &syn::Attribute) -> Vec<(syn::Meta, bool)> {
    let applied = applied_under(attr).into_iter();
    applied
        .map(|(meta, when)| {
            let only_tests = requires_test(&when);
            (meta, only_tests)
        })
        .collect()
}

/// The metas `attr` may apply in a build with `test` or without, each with
/// whether it certainly does (`true`) or only where an open condition holds.
/// Operation: filter over the applied metas.
pub(crate) fn applied_maybe_in(attr: &syn::Attribute, test: bool) -> Vec<(syn::Meta, bool)> {
    let applied = applied_under(attr).into_iter();
    applied
        .filter_map(|(meta, when)| {
            let there = when.clone().and(build(test));
            let missing = when.not().and(build(test));
            there.can_hold().then(|| (meta, missing.never_holds()))
        })
        .collect()
}

/// What `attr` puts on its item, each with when it does: the conditions of
/// all the `cfg_attr`s on the way together (`cfg_attr(test, cfg_attr(not(test),
/// x))` puts on nothing). Nothing no build gets.
/// Operation: worklist over nested `cfg_attr`s, no own calls.
pub(crate) fn applied_under(attr: &syn::Attribute) -> Vec<(syn::Meta, Formula)> {
    let mut applied = Vec::new();
    let mut open = vec![(attr.meta.clone(), Formula::True)];
    while let Some((meta, around)) = open.pop() {
        let Some((condition, added)) = cfg_attr_parts(&meta) else {
            applied.push((meta, around));
            continue;
        };
        let when = around.and(condition);
        // Taken from the end, so the first of them goes last: in source
        // order, as rustc applies them (a later lint level wins).
        if when.can_hold() {
            open.extend(added.into_iter().rev().map(|meta| (meta, when.clone())));
        }
    }
    applied
}

/// A `cfg_attr`'s condition and the attributes it adds; `None` for any
/// other attribute. A condition that does not parse (`version("1.80")`) is
/// open; attributes that do not parse add nothing.
/// Operation: path test, sequential parse.
pub(crate) fn cfg_attr_parts(meta: &syn::Meta) -> Option<(Formula, Vec<syn::Meta>)> {
    let syn::Meta::List(list) = meta else {
        return None;
    };
    if !list
        .path
        .get_ident()
        .is_some_and(|i| i.unraw() == "cfg_attr")
    {
        return None;
    }
    let parts = |input: ParseStream<'_>| {
        let condition = match predicate(&input.fork()) {
            Ok(_) => predicate(input)?,
            Err(_) => {
                let mut skipped = proc_macro2::TokenStream::new();
                while !input.is_empty() && !input.peek(Token![,]) {
                    skipped.extend([input.parse::<proc_macro2::TokenTree>()?]);
                }
                unreadable(&skipped)
            }
        };
        input.parse::<Token![,]>()?;
        let added = Punctuated::<syn::Meta, Token![,]>::parse_terminated(input);
        Ok((
            condition,
            added.map(|a| a.into_iter().collect()).unwrap_or_default(),
        ))
    };
    let unread = || (unreadable(&list.tokens), Vec::new());
    Some(list.parse_args_with(parts).unwrap_or_else(|_| unread()))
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
        let first = first.map(|segment| syn::ext::IdentExt::unraw(&segment.ident).to_string());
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
    // A test only where the item is there, with `test`, and the attribute
    // applies: all three in one build (`#[cfg(not(test))] #[cfg_attr(test,
    // test)]` is none, nor `#[cfg(any())] #[test]`).
    let entry = present(attrs).and(build(true)).and(test_condition(attrs));
    entry.can_hold()
}

/// When one of `attrs` makes its item a test: any `cfg_attr` on the way to
/// a test attribute holding.
/// Operation: fold over the applied metas.
fn test_condition(attrs: &[syn::Attribute]) -> Formula {
    let applied = attrs.iter().flat_map(applied_under);
    let tests = applied.filter(|(meta, _)| is_test_path(meta.path()));
    tests.fold(Formula::False, |found, (_, when)| found.or(when))
}

/// Whether an item with these attributes is test code for the dead-code and
/// test checks: there in test builds only, or a function that is a test in
/// every build it is in without `test` (where rustc strips it) — `#[test]`,
/// and the pair `cfg_attr(not(x), test)` + `cfg_attr(x, wasm_bindgen_test)`.
/// One that is an ordinary function in some build without `test` is
/// production code there, whatever it is besides: `cfg_attr(test, test)`, or
/// `cfg_attr(feature = "f", test)` called by `main` with `f` off.
/// Operation: two questions.
pub(crate) fn is_test_code(attrs: &[syn::Attribute], is_fn: bool) -> bool {
    let ordinary = present(attrs)
        .and(build(false))
        .and(test_condition(attrs).not());
    has_cfg_test(attrs) || (is_fn && has_test_attr(attrs) && ordinary.never_holds())
}

/// Whether a path names a test attribute (`test`, `tokio::test`, `rstest`).
/// Operation: last segment lookup.
fn is_test_path(path: &syn::Path) -> bool {
    let last = path.segments.last().map(|last| last.ident.unraw());
    last.is_some_and(|last| TEST_ATTRIBUTES.iter().any(|name| last == name))
}

/// Whether an item with these attributes is test code, and all that is in it. The
/// `#[test]` family counts on a function only: on a type `#[proptest(…)]` is what
/// `#[derive(Arbitrary)]` reads there. It counts where a build without `test`
/// may have it too, which leaves such a function out (`cfg_attr(not(wasm),
/// test)` beside `cfg_attr(wasm, wasm_bindgen_test)`); one only a test build
/// makes a test (`cfg_attr(test, test)`) is an ordinary function in the
/// other, so production code that is a test besides.
/// Operation: two attribute checks, own calls in closures.
pub(crate) fn is_test_scope(attrs: &[syn::Attribute], is_fn: bool) -> bool {
    let everywhere = |attr: &syn::Attribute| {
        let applied = applied_maybe_in(attr, false);
        applied.iter().any(|(meta, _)| is_test_path(meta.path()))
    };
    let is_test = || attrs.iter().any(everywhere) && !never_present(attrs);
    has_cfg_test(attrs) || (is_fn && is_test())
}
