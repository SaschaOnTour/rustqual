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

/// True if an item with `attrs` is there in test builds only: a `cfg` only
/// a test build satisfies (`#[cfg(test)]`, `#[cfg(all(test, feature =
/// "x"))]`), also behind a `cfg_attr` (`#[cfg_attr(all(), cfg(test))]`,
/// `#[cfg_attr(not(test), cfg(any()))]`). Not `any(test, …)`, which other
/// builds satisfy too.
/// Operation: attribute fold, own call in the closure.
pub fn has_cfg_test(attrs: &[syn::Attribute]) -> bool {
    requires_test(present(attrs))
}

/// Whether an item with these attributes is in no build at all (`cfg(any())`).
/// Operation: delegation.
pub(crate) fn never_present(attrs: &[syn::Attribute]) -> bool {
    never_holds(present(attrs))
}

/// When an item with these attributes is there: when all of them let it be.
/// Operation: fold over the attributes.
fn present(attrs: &[syn::Attribute]) -> Condition {
    let presence = attrs.iter().map(|attr| presence(&attr.meta));
    Condition {
        with_test: all_of(presence.clone().map(|c| c.with_test)),
        without_test: all_of(presence.map(|c| c.without_test)),
    }
}

// qual:recursive
/// When the item an attribute stands on is there: what a `cfg` says; for a
/// `cfg_attr`, where its condition fails or what it adds says so; always for
/// anything else. A `cfg` that does not parse is open.
/// Operation: attribute dispatch, recursion over what a `cfg_attr` adds.
fn presence(meta: &syn::Meta) -> Condition {
    let both = |truth| Condition {
        with_test: truth,
        without_test: truth,
    };
    let is_cfg = meta.path().get_ident().is_some_and(|i| i.unraw() == "cfg");
    if let Some((condition, added)) = cfg_attr_parts(meta) {
        let added: Vec<Condition> = added.iter().map(presence).collect();
        let one = |pick: fn(&Condition) -> Truth| {
            let applied = all_of(added.iter().map(pick));
            any_of([not_of([pick(&condition)].into_iter()), applied].into_iter())
        };
        return Condition {
            with_test: one(|c| c.with_test),
            without_test: one(|c| c.without_test),
        };
    }
    match meta {
        syn::Meta::List(list) if is_cfg => {
            list.parse_args_with(condition).unwrap_or(both(Truth::Open))
        }
        _ if is_cfg => both(Truth::Open),
        _ => both(Truth::Holds),
    }
}

/// What a `cfg` condition is in a build: known to hold, known not to, or
/// open (a feature, a target, an option of the build).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Truth {
    Holds,
    Fails,
    Open,
}

/// A `cfg` condition, by what it is with and without `test`.
#[derive(Clone, Copy, Debug)]
struct Condition {
    with_test: Truth,
    without_test: Truth,
}

/// Whether a condition holds in test builds only: no build without `test`
/// satisfies it, some build with it may.
/// Operation: comparisons.
fn requires_test(condition: Condition) -> bool {
    condition.without_test == Truth::Fails && condition.with_test != Truth::Fails
}

/// Whether no build satisfies a condition (`any()`, `false`).
/// Operation: comparisons.
fn never_holds(condition: Condition) -> bool {
    condition.with_test == Truth::Fails && condition.without_test == Truth::Fails
}

/// A whole `cfg` condition, a trailing comma allowed.
/// Operation: one predicate, then the end.
fn condition(input: ParseStream<'_>) -> syn::Result<Condition> {
    let found = predicate(input)?;
    input.parse::<Option<Token![,]>>()?;
    Ok(found)
}

// qual:recursive
/// One predicate of a condition: `test`, `key = "value"`, `true`/`false`,
/// `all(…)`, `any(…)`, `not(…)`; raw names are their plain ones.
/// Operation: sequential parse, the operands by recursion.
fn predicate(input: ParseStream<'_>) -> syn::Result<Condition> {
    let both = |truth| Condition {
        with_test: truth,
        without_test: truth,
    };
    if let Some(literal) = input.parse::<Option<syn::LitBool>>()? {
        return Ok(both(if literal.value {
            Truth::Holds
        } else {
            Truth::Fails
        }));
    }
    let name = input.call(syn::Ident::parse_any)?.unraw().to_string();
    if input.parse::<Option<Token![=]>>()?.is_some() {
        input.parse::<syn::Lit>()?;
        return Ok(both(Truth::Open));
    }
    if !input.peek(syn::token::Paren) {
        return Ok(match name.as_str() {
            "test" => Condition {
                with_test: Truth::Holds,
                without_test: Truth::Fails,
            },
            // rustdoc's test build: never a build without tests, but not
            // one with `test` either.
            "doctest" => Condition {
                with_test: Truth::Open,
                without_test: Truth::Fails,
            },
            _ => both(Truth::Open),
        });
    }
    let content;
    syn::parenthesized!(content in input);
    if !matches!(name.as_str(), "all" | "any" | "not") {
        // `version("1.80")`, `accessible(::a::b)`: arguments of their own.
        content.parse::<proc_macro2::TokenStream>()?;
        return Ok(both(Truth::Open));
    }
    let operands = Punctuated::<Condition, Token![,]>::parse_terminated_with(&content, predicate)?;
    let operands: Vec<Condition> = operands.into_iter().collect();
    let fold = |pick: fn(&Condition) -> Truth| {
        let truths = operands.iter().map(pick);
        match name.as_str() {
            "all" => all_of(truths),
            "any" => any_of(truths),
            "not" => not_of(truths),
            _ => Truth::Open,
        }
    };
    Ok(Condition {
        with_test: fold(|c| c.with_test),
        without_test: fold(|c| c.without_test),
    })
}

/// Operation: fold, no own calls.
fn all_of(truths: impl Iterator<Item = Truth>) -> Truth {
    truths.fold(Truth::Holds, |found, truth| match (found, truth) {
        (Truth::Fails, _) | (_, Truth::Fails) => Truth::Fails,
        (Truth::Open, _) | (_, Truth::Open) => Truth::Open,
        _ => Truth::Holds,
    })
}

/// Operation: fold, no own calls.
fn any_of(truths: impl Iterator<Item = Truth>) -> Truth {
    truths.fold(Truth::Fails, |found, truth| match (found, truth) {
        (Truth::Holds, _) | (_, Truth::Holds) => Truth::Holds,
        (Truth::Open, _) | (_, Truth::Open) => Truth::Open,
        _ => Truth::Fails,
    })
}

/// `not` of its one operand; anything else is no condition rustc takes.
/// Operation: match, no own calls.
fn not_of(mut truths: impl Iterator<Item = Truth>) -> Truth {
    match (truths.next(), truths.next()) {
        (Some(Truth::Holds), None) => Truth::Fails,
        (Some(Truth::Fails), None) => Truth::Holds,
        _ => Truth::Open,
    }
}

/// What `attr` puts on its item: itself, or everything a `cfg_attr` would add —
/// never its condition, nothing behind one no build satisfies. Each with
/// whether only a test build gets it.
/// Operation: delegation, one map.
pub(crate) fn applied_metas(attr: &syn::Attribute) -> Vec<(syn::Meta, bool)> {
    let applied = applied_under(attr).into_iter();
    applied
        .map(|(meta, when)| (meta, requires_test(when)))
        .collect()
}

/// The metas `attr` may apply in a build with `test` or without, each with
/// whether it certainly does (`true`) or only where an open condition holds.
/// Operation: filter over the applied metas.
pub(crate) fn applied_maybe_in(attr: &syn::Attribute, test: bool) -> Vec<(syn::Meta, bool)> {
    let truth = |when: &Condition| match test {
        true => when.with_test,
        false => when.without_test,
    };
    let applied = applied_under(attr).into_iter();
    applied
        .filter_map(|(meta, when)| match truth(&when) {
            Truth::Fails => None,
            found => Some((meta, found == Truth::Holds)),
        })
        .collect()
}

/// Whether an item with these attributes may be in a build with `test` or
/// without: its `cfg`s do not certainly leave it out.
/// Operation: one comparison.
pub(crate) fn may_be_present_in(attrs: &[syn::Attribute], test: bool) -> bool {
    let condition = present(attrs);
    let truth = match test {
        true => condition.with_test,
        false => condition.without_test,
    };
    truth != Truth::Fails
}

/// What `attr` certainly puts on its item in a build with `test` or in one
/// without: each `cfg_attr` on the way holds there.
/// Operation: one filter.
pub(crate) fn applied_in(attr: &syn::Attribute, test: bool) -> Vec<syn::Meta> {
    let applied = applied_maybe_in(attr, test).into_iter();
    applied
        .filter(|(_, certain)| *certain)
        .map(|(meta, _)| meta)
        .collect()
}

/// What `attr` puts on its item, each with when it does: the conditions of
/// all the `cfg_attr`s on the way together (`cfg_attr(test, cfg_attr(not(test),
/// x))` puts on nothing). Nothing no build gets.
/// Operation: worklist over nested `cfg_attr`s, no own calls.
fn applied_under(attr: &syn::Attribute) -> Vec<(syn::Meta, Condition)> {
    let always = Condition {
        with_test: Truth::Holds,
        without_test: Truth::Holds,
    };
    let mut applied = Vec::new();
    let mut open = vec![(attr.meta.clone(), always)];
    while let Some((meta, around)) = open.pop() {
        let Some((condition, added)) = cfg_attr_parts(&meta) else {
            applied.push((meta, around));
            continue;
        };
        let pair = |a: Truth, b: Truth| all_of([a, b].into_iter());
        let when = Condition {
            with_test: pair(around.with_test, condition.with_test),
            without_test: pair(around.without_test, condition.without_test),
        };
        if !never_holds(when) {
            open.extend(added.into_iter().map(|meta| (meta, when)));
        }
    }
    applied
}

/// A `cfg_attr`'s condition and the attributes it adds; `None` for any
/// other attribute. A condition that does not parse (`version("1.80")`) is
/// open; attributes that do not parse add nothing.
/// Operation: path test, sequential parse.
fn cfg_attr_parts(meta: &syn::Meta) -> Option<(Condition, Vec<syn::Meta>)> {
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
    let open = Condition {
        with_test: Truth::Open,
        without_test: Truth::Open,
    };
    let parts = |input: ParseStream<'_>| {
        let condition = match predicate(&input.fork()) {
            Ok(_) => predicate(input)?,
            Err(_) => {
                while !input.is_empty() && !input.peek(Token![,]) {
                    input.parse::<proc_macro2::TokenTree>()?;
                }
                open
            }
        };
        input.parse::<Token![,]>()?;
        let added = Punctuated::<syn::Meta, Token![,]>::parse_terminated(input);
        Ok((
            condition,
            added.map(|a| a.into_iter().collect()).unwrap_or_default(),
        ))
    };
    Some(list.parse_args_with(parts).unwrap_or((open, Vec::new())))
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
    let applies_test = |attr: &syn::Attribute| {
        let applied = applied_metas(attr);
        applied.iter().any(|(meta, _)| is_test_path(meta.path()))
    };
    // An item no build has is no test either (`#[cfg(any())] #[test]`).
    attrs.iter().any(applies_test) && !never_present(attrs)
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
