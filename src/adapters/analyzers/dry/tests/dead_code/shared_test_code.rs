//! Code that test targets share (`tests/common/mod.rs`): mounted by each
//! target, under the lint level of the line that mounts it.

use super::test_code::dead_in;
use super::*;

#[test]
fn an_allow_on_the_line_that_mounts_shared_test_code_covers_it() {
    // `#[allow(dead_code)] mod common;` in a test target: what one target
    // does not use of the shared module is no finding. Without the allow the
    // module is judged, so the target does mount it.
    let common = "pub fn used() {}\npub fn unused() {}";
    for (target, expected) in [
        (
            "#[allow(dead_code)] mod common;\n#[test] fn t() { common::used(); }",
            vec![],
        ),
        (
            "mod common;\n#[test] fn t() { common::used(); }",
            vec!["unused"],
        ),
    ] {
        let found = dead_in(&[
            ("src/lib.rs", ""),
            ("tests/it.rs", target),
            ("tests/common/mod.rs", common),
        ]);
        assert_eq!(
            names_of_kind(&found, DeadCodeKind::Uncalled),
            expected,
            "{target}"
        );
    }
    let found = dead_in(&[
        ("src/lib.rs", ""),
        (
            "tests/suite/main.rs",
            "#[allow(unused)] mod helpers;\n#[test] fn t() { helpers::used(); }",
        ),
        ("tests/suite/helpers.rs", common),
    ]);
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        Vec::<&str>::new()
    );
}

#[test]
fn an_allow_on_an_inline_module_around_the_mount_covers_the_file() {
    for (target, expected) in [
        ("#[allow(dead_code)] mod t { pub mod shared; }", vec![]),
        (
            "#[allow(dead_code)] mod t { #[deny(dead_code)] pub mod shared; }",
            vec!["unused"],
        ),
        ("mod t { pub mod shared; }", vec!["unused"]),
    ] {
        let found = dead_in(&[
            ("src/lib.rs", ""),
            ("tests/it.rs", target),
            ("tests/t/shared.rs", "fn unused() {}"),
        ]);
        assert_eq!(
            names_of_kind(&found, DeadCodeKind::Uncalled),
            expected,
            "{target}"
        );
    }
}

#[test]
fn a_file_of_tests_a_library_mounts_is_judged() {
    let found = dead_in(&[
        (
            "src/lib.rs",
            "#[cfg(test)] #[path = \"../tests/support/mod.rs\"] mod support;",
        ),
        (
            "tests/support/mod.rs",
            "fn unused() {}\n#[test] fn check() {}",
        ),
    ]);
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["unused"]);
}

#[test]
fn a_module_a_file_mounted_by_path_declares_lives_beside_it() {
    // rustc keeps the modules of a file it loaded by `#[path]` in that
    // file's own directory, as for a `mod.rs`.
    let found = dead_in(&[
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "#[path = \"ui/foo.rs\"] mod ui;\n#[test] fn t() { ui::goal(); }",
        ),
        (
            "tests/ui/foo.rs",
            "pub fn goal() { extra::go() }\nmod extra;",
        ),
        (
            "tests/ui/extra.rs",
            "pub fn go() {}\npub fn unreachable() {}",
        ),
    ]);
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        ["unreachable"]
    );
}

#[test]
fn a_file_mounted_both_ways_keeps_the_modules_of_each_mount() {
    // Production mounts `foo.rs` plainly, so its `helpers` is
    // `foo/helpers.rs`; the test loading it by `#[path]` compiles
    // `src/helpers.rs` as its `helpers` besides, which stays test code.
    let found = dead_in(&[
        (
            "src/lib.rs",
            "mod foo;\n#[cfg(test)]\nmod helpers;\n// qual:api\npub fn run() -> u8 { foo::go() }",
        ),
        (
            "src/foo.rs",
            "mod helpers;\npub fn go() -> u8 { helpers::real() }",
        ),
        ("src/foo/helpers.rs", "pub fn real() -> u8 { 1 }"),
        (
            "src/helpers.rs",
            "pub fn real() -> u8 { 1 }\npub fn fixture() -> u8 { 2 }\n#[test] fn t() { assert_eq!(fixture(), 2); }",
        ),
        (
            "tests/it.rs",
            "#[path = \"../src/foo.rs\"]\nmod foo;\n#[test] fn t() { assert_eq!(foo::go(), 1); }",
        ),
    ]);
    let named = |name: &str| found.iter().any(|w| w.qualified_name.ends_with(name));
    assert!(!named("fixture") && !named("real"), "{found:?}");
}
