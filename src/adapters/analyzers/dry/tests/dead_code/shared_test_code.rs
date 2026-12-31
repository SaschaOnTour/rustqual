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
