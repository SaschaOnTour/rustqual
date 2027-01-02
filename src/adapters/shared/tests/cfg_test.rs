use crate::adapters::shared::cfg_test::{applied_metas, has_cfg_test, has_test_attr};
use proptest::prelude::*;

/// Parse a single free function and return its attributes.
fn fn_attrs(code: &str) -> Vec<syn::Attribute> {
    let file = syn::parse_file(code).expect("parse failed");
    match &file.items[0] {
        syn::Item::Fn(f) => f.attrs.clone(),
        _ => panic!("expected a free fn"),
    }
}

#[test]
fn bare_test_attribute_recognized() {
    assert!(has_test_attr(&fn_attrs("#[test] fn t() {}")));
}

#[test]
fn framework_test_attributes_recognized() {
    // Any attribute whose path ends in `test` is a test entry point:
    // the async-runtime test macros all follow this shape.
    assert!(
        has_test_attr(&fn_attrs(
            "#[tokio::test(flavor = \"multi_thread\")] async fn t() {}"
        )),
        "#[tokio::test] must be recognised"
    );
    assert!(
        has_test_attr(&fn_attrs("#[async_std::test] async fn t() {}")),
        "#[async_std::test] must be recognised"
    );
    assert!(
        has_test_attr(&fn_attrs("#[googletest::test] fn t() {}")),
        "#[googletest::test] must be recognised"
    );
    // The renamed-macro frameworks that do not end in `test`:
    assert!(
        has_test_attr(&fn_attrs("#[rstest] fn t() {}")),
        "#[rstest] must be recognised"
    );
    assert!(
        has_test_attr(&fn_attrs("#[test_case(1)] fn t() {}")),
        "#[test_case] must be recognised"
    );
    assert!(
        has_test_attr(&fn_attrs("#[quickcheck] fn prop(x: u8) -> bool { true }")),
        "#[quickcheck] must be recognised"
    );
}

#[test]
fn non_test_attributes_not_recognized() {
    assert!(!has_test_attr(&fn_attrs("#[inline] fn t() {}")));
    assert!(!has_test_attr(&fn_attrs("#[allow(dead_code)] fn t() {}")));
    // `#[cfg(test)]` is a separate signal handled by has_cfg_test, not
    // has_test_attr — keep the two predicates distinct.
    assert!(!has_test_attr(&fn_attrs("#[cfg(test)] fn t() {}")));
}

#[test]
fn cfg_test_attribute_still_distinct() {
    assert!(has_cfg_test(&fn_attrs("#[cfg(test)] fn t() {}")));
    assert!(!has_cfg_test(&fn_attrs("#[test] fn t() {}")));
}

/// Canonical attribute matrix: `(decorated fn, has_test_attr?, has_cfg_test?)`.
/// One row per recognised entry-point form + edge spellings + the cfg(test) /
/// test distinction. A missed variant here is exactly the v1.3.0 bug class.
const ATTR_MATRIX: &[(&str, bool, bool)] = &[
    ("#[test] fn t() {}", true, false),
    ("#[::core::prelude::v1::test] fn t() {}", true, false),
    ("#[tokio::test] async fn t() {}", true, false),
    (
        "#[tokio::test(flavor = \"multi_thread\")] async fn t() {}",
        true,
        false,
    ),
    ("#[async_std::test] async fn t() {}", true, false),
    ("#[googletest::test] fn t() {}", true, false),
    ("#[rstest] fn t() {}", true, false),
    ("#[rstest::rstest] fn t() {}", true, false),
    ("#[test_case(1)] fn t() {}", true, false),
    ("#[quickcheck] fn p(x: u8) -> bool { true }", true, false),
    ("#[test_matrix(1..3)] fn p(x: u8) {}", true, false),
    ("#[gtest] fn adds() {}", true, false),
    ("#[wasm_bindgen_test] async fn renders() {}", true, false),
    ("#[test_strategy::proptest] fn p(x: u8) {}", true, false),
    ("#[proptest::property_test] fn p(x: u8) {}", true, false),
    ("#[cfg(test)] fn t() {}", false, true),
    ("#[cfg(test)]\n#[test] fn t() {}", true, true),
    // Compiled in test builds only, whatever else is required.
    ("#[cfg(all(test, feature = \"x\"))] fn t() {}", false, true),
    (
        "#[cfg(all(unix, all(not(miri), test)))] fn t() {}",
        false,
        true,
    ),
    ("#[cfg(any(test))] fn t() {}", false, true),
    (
        "#[cfg(any(all(test, unix), all(test, windows)))] fn t() {}",
        false,
        true,
    ),
    // Compiled in some other build too.
    ("#[cfg(any(test, feature = \"x\"))] fn t() {}", false, false),
    ("#[cfg(any())] fn t() {}", false, false),
    ("#[cfg(not(test))] fn t() {}", false, false),
    ("#[cfg(not(all(test, loom)))] fn t() {}", false, false),
    ("#[cfg(all(unix, not(test)))] fn t() {}", false, false),
    ("#[cfg(feature = \"test\")] fn t() {}", false, false),
    ("#[cfg_attr(test, inline)] fn t() {}", false, false),
    ("#[inline] fn t() {}", false, false),
    ("#[allow(dead_code)] fn t() {}", false, false),
    ("#[doc = \"x\"] fn t() {}", false, false),
    ("fn t() {}", false, false),
];

#[test]
fn test_attribute_variant_matrix() {
    for (code, want_test, want_cfg) in ATTR_MATRIX {
        let attrs = fn_attrs(code);
        assert_eq!(has_test_attr(&attrs), *want_test, "has_test_attr: {code}");
        assert_eq!(has_cfg_test(&attrs), *want_cfg, "has_cfg_test: {code}");
    }
}

proptest! {
    /// `has_test_attr` recognises a `…::test` entry point under ANY module-path
    /// prefix and depth (`#[a::b::test]`), not just the bare `#[test]` — the
    /// "last path segment is `test`" contract, checked generatively.
    #[test]
    fn qualified_test_path_always_recognized(
        prefix in prop::collection::vec(
            prop::sample::select(vec!["tokio", "async_std", "rt", "crate", "a", "b"]),
            0..4usize,
        )
    ) {
        let path: String = prefix.iter().map(|s| format!("{s}::")).collect();
        let code = format!("#[{path}test] fn t() {{}}");
        prop_assert!(
            has_test_attr(&fn_attrs(&code)),
            "qualified test path not recognised: {code}"
        );
    }

    /// A single non-test attribute ident is never a test entry point. Draws from
    /// real attribute names so every case parses.
    #[test]
    fn non_test_attribute_never_recognized(
        attr in prop::sample::select(vec![
            "inline", "cold", "must_use", "no_mangle", "non_exhaustive", "ignore",
        ])
    ) {
        let code = format!("#[{attr}] fn t() {{}}");
        prop_assert!(!has_test_attr(&fn_attrs(&code)), "false positive: {code}");
    }
}

#[test]
fn a_cfg_attr_applies_its_attributes_never_its_conditions() {
    let attr: syn::Attribute =
        syn::parse_quote!(#[cfg_attr(test, inline, cfg_attr(unix, cold), must_use)]);
    let mut applied: Vec<(String, bool)> = applied_metas(&attr)
        .iter()
        .map(|(meta, in_test)| (meta.path().segments[0].ident.to_string(), *in_test))
        .collect();
    applied.sort();
    let expected = ["cold", "inline", "must_use"].map(|name| (name.to_string(), true));
    assert_eq!(applied, expected);
    let other: syn::Attribute = syn::parse_quote!(#[cfg_attr(not(test), cold)]);
    assert!(!applied_metas(&other)[0].1);
}

#[test]
fn a_test_attribute_behind_a_cfg_attr_counts() {
    for attr in [
        "#[cfg_attr(test, test)]",
        "#[cfg_attr(not(miri), test)]",
        "#[cfg_attr(unix, test, ignore)]",
        "#[cfg_attr(unix, tokio::test(flavor = \"current_thread\"))]",
    ] {
        assert!(
            has_test_attr(&fn_attrs(&format!("{attr} fn t() {{}}"))),
            "{attr}"
        );
    }
    assert!(!has_test_attr(&fn_attrs(
        "#[cfg_attr(test, inline)] fn t() {}"
    )));
}

#[test]
fn a_cfg_attr_may_have_a_literal_condition() {
    let always: syn::Attribute = syn::parse_quote!(#[cfg_attr(true, unsafe(no_mangle), cold)]);
    assert_eq!(applied_metas(&always).len(), 2);
    let never: syn::Attribute = syn::parse_quote!(#[cfg_attr(false, unsafe(no_mangle))]);
    assert!(applied_metas(&never).is_empty());
}

/// The attributes of `cases` for which `check` does not give the answer
/// paired with them.
fn misjudged<'a>(cases: &[(&'a str, bool)], check: fn(&[syn::Attribute]) -> bool) -> Vec<&'a str> {
    let wrong = |(attr, expected): &&(&str, bool)| {
        check(&fn_attrs(&format!("{attr} fn t() {{}}"))) != *expected
    };
    cases.iter().filter(wrong).map(|(attr, _)| *attr).collect()
}

#[test]
fn a_cfg_counts_as_test_where_no_build_without_test_satisfies_it() {
    let cases = [
        ("#[cfg(test)]", true),
        ("#[cfg(test,)]", true),
        ("#[cfg(r#test)]", true),
        ("#[r#cfg(test)]", true),
        ("#[cfg(all(test, true))]", true),
        ("#[cfg(any(test, false))]", true),
        ("#[cfg(not(not(test)))]", true),
        ("#[cfg_attr(all(), cfg(test))]", true),
        ("#[cfg_attr(true, cfg(test))]", true),
        ("#[cfg(any(test, feature = \"extra\"))]", false),
        ("#[cfg(not(test))]", false),
        ("#[cfg(any())]", false),
        ("#[cfg_attr(feature = \"x\", cfg(test))]", false),
        ("#[cfg_attr(test, cfg(test))]", false),
        ("#[cfg_attr(not(test), cfg(any()))]", true),
        ("#[cfg_attr(not(test), cfg(false))]", true),
        ("#[cfg(any(test, doctest))]", true),
        ("#[cfg_attr(feature = \"x\", cfg(any()))]", false),
        ("#[cfg_attr(version(\"1.80\"), cfg(test))]", false),
        ("#[cfg(version(\"1.80\"))]", false),
        ("#[cfg(all(test, not(doctest)))]", true),
        // rustdoc's builds compile nothing: code behind `doctest` is in none.
        ("#[cfg(doctest)]", false),
        ("#[cfg(doc)]", false),
        ("#[cfg(all(test, version(\"1.80\")))]", true),
        ("#[cfg(all(test, accessible(::std::mem)))]", true),
    ];
    assert_eq!(misjudged(&cases, has_cfg_test), Vec::<&str>::new());
    let tests = [
        ("#[r#test]", true),
        ("#[cfg_attr(any(), test)]", false),
        ("#[cfg_attr(false, test)]", false),
        ("#[cfg_attr(not(any()), test)]", true),
        ("#[cfg_attr(version(\"1.80\"), test)]", true),
    ];
    assert_eq!(misjudged(&tests, has_test_attr), Vec::<&str>::new());
}

#[test]
fn conditions_that_hold_together_are_read_together() {
    use crate::adapters::shared::cfg_test::never_present;
    let never = [
        ("#[cfg(feature = \"x\")] #[cfg(not(feature = \"x\"))]", true),
        (
            "#[cfg(target_os = \"linux\")] #[cfg(target_os = \"windows\")]",
            true,
        ),
        ("#[cfg(doc)]", true),
        ("#[cfg(doctest)]", true),
        ("#[cfg(not(doc))]", false),
        ("#[cfg(unix)] #[cfg(target_family = \"unix\")]", false),
        ("#[cfg(unix)] #[cfg(not(target_family = \"unix\"))]", true),
        // A target may be `unix` and `wasm` at once (emscripten).
        (
            "#[cfg(target_family = \"unix\")] #[cfg(target_family = \"wasm\")]",
            false,
        ),
        ("#[cfg(feature = \"a\")] #[cfg(feature = \"b\")]", false),
        (
            "#[cfg(version(\"1.80\"))] #[cfg(not(version(\"1.80\")))]",
            true,
        ),
    ];
    assert_eq!(misjudged(&never, never_present), Vec::<&str>::new());
}
