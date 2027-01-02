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
    for import in [
        "#[cfg(any())] use nowhere::test;\n",
        "#[cfg(any())] mod unused { use nowhere::test; }\n",
        "#[cfg(test)] mod unused { #[cfg(not(test))] use nowhere::test; }\n",
        "#[cfg(feature = \"x\")] mod a { #[cfg(not(feature = \"x\"))] mod b { use nowhere::test; } }\n",
        "const _: () = { #[cfg(any())] { use nowhere::test; } };\n",
        "#[allow(dead_code)] trait T { #[cfg(any())] fn f() { use nowhere::test; } }\n",
        "#[allow(dead_code)] fn f() { #[cfg(any())] let _x = { use nowhere::test; }; }\n",
        "#[allow(dead_code)] fn f(x: u8) { match x { #[cfg(any())] 0 => { use nowhere::test; } _ => {} } }\n",
        "use core::prelude::v1::test;\n",
        "use std::prelude::rust_2021::{test as test};\n",
    ] {
        // A test no build has is gone, whatever its import.
        after(import, &["NoSut ok", "Untested compute"], &["compute"]);
    }
}

#[test]
fn an_import_of_test_elsewhere_in_the_file_hides_the_built_in_known_limit() {
    // Whether a `use` gives the name `test` is one answer for the whole
    // file, by name only: an import in another module, or of a type, keeps
    // `#[test]` from being read as the built-in. The statement only a build
    // without `test` has then stays, and the gap is missed; a test no build
    // has stays too, and is reported dead.
    for import in [
        "mod unrelated { use std::fmt::Debug as test; }\n",
        "use std::string::String as test;\n",
    ] {
        after(import, &[], &["gone"]);
    }
}

/// Checks that after `import`, a test gap (`with_a_test_gap`) gives no dead
/// code and the test findings `gap`, and a test no build has that calls a
/// function gives the dead code `gone`.
fn after(import: &str, gap: &[&str], gone: &[&str]) {
    let (found, tq) = judged(&with_a_test_gap(import));
    assert!(
        found.is_empty() && names(&tq, gap),
        "{import}: {found:?} {tq:?}"
    );
    let test = "pub fn compute() {}\n#[cfg(not(test))] #[test] fn gone() { compute() }";
    let (found, _) = judged(&format!("{import}{test}"));
    assert!(names(&found, gone), "{import}: {found:?}");
}

/// `import`, then a test that runs nothing (its call is in a build without
/// `test` only) beside the function it should test.
fn with_a_test_gap(import: &str) -> String {
    let work = "pub fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    format!("{import}{work}#[test] fn ok() {{ #[cfg(not(test))] compute(); assert!(true); }}")
}
