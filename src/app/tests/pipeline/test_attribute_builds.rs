//! Which attribute is the built-in `#[test]`, which a build without the
//! harness drops with its item.

use super::absent_code::{judged, names};

#[test]
fn the_test_attribute_in_every_spelling_adds_the_test_build() {
    // `#[r#test]`, the prelude path and a `cfg_attr` giving it are the
    // built-in `#[test]`: a build without the harness drops the function.
    let work = "pub fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    let helper = "pub fn compute() -> u8 { 1 }\n";
    for attribute in [
        "test",
        "r#test",
        "core::prelude::v1::test",
        "cfg_attr(all(), test)",
    ] {
        let code = format!(
            "{work}#[{attribute}] fn ok() {{ #[cfg(not(test))] compute(); assert!(true); }}"
        );
        let (found, tq) = judged(&code);
        assert!(found.is_empty(), "{attribute}: {found:?}");
        assert!(
            names(&tq, &["NoSut ok", "Untested compute"]),
            "{attribute}: {tq:?}"
        );
        let code = format!("{helper}#[cfg(not(test))] #[{attribute}] fn gone() {{ compute(); }}");
        let (found, tq) = judged(&code);
        assert!(
            names(&found, &["compute"]) && tq.is_empty(),
            "{attribute}: {found:?} {tq:?}"
        );
    }
    // Added where there is no `test`, it takes the function out of every
    // build but the test build, where it is an ordinary function.
    let code = format!("{helper}#[cfg_attr(not(test), test)] fn only() {{ compute(); }}");
    let (found, tq) = judged(&code);
    assert!(
        names(&found, &["compute", "only"]) && tq.is_empty(),
        "{found:?} {tq:?}"
    );
}

#[test]
fn an_attribute_of_one_s_own_named_test_keeps_its_item() {
    // `use mac::passthrough as test;` makes `#[test]` an attribute macro that
    // may keep its item in every build; a module of one's own named like a
    // prelude of `std` is no prelude.
    let helper = "pub fn compute() -> u8 { 1 }\n";
    for (import, attribute) in [
        ("use mac::passthrough as test;\n", "test"),
        ("use mac::{test};\n", "test"),
        // An import only some builds have still gives the name there.
        (
            "#[cfg(feature = \"x\")] use mac::passthrough as test;\n",
            "test",
        ),
        ("", "std::prelude::custom::test"),
    ] {
        let code = format!(
            "{import}{helper}#[cfg(not(test))] #[{attribute}] fn kept() {{ compute(); }}\n// qual:api\npub fn work() {{ #[cfg(not(test))] kept(); }}"
        );
        let (found, _) = judged(&code);
        assert!(found.is_empty(), "{attribute}: {found:?}");
    }
}

#[test]
fn an_import_of_test_no_build_has_or_of_the_prelude_s_leaves_the_built_in() {
    // Neither gives `test` another meaning: `#[test]` is still the built-in,
    // the test counts and the statement only a build without `test` has
    // calls nothing.
    let work = "pub fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    for import in [
        "#[cfg(any())] use nowhere::test;\n",
        "use core::prelude::v1::test;\n",
        "use std::prelude::rust_2021::{test as test};\n",
    ] {
        let code = format!(
            "{import}{work}#[test] fn ok() {{ #[cfg(not(test))] compute(); assert!(true); }}"
        );
        let (found, tq) = judged(&code);
        assert!(found.is_empty(), "{import}: {found:?}");
        assert!(
            names(&tq, &["NoSut ok", "Untested compute"]),
            "{import}: {tq:?}"
        );
    }
}
