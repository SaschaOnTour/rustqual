//! A run over one file has no crate root in its set to ask, so
//! nothing says whether a `tests/` directory belongs to a package. A file in
//! one outside of a `src/` is taken for an integration test then, so a run
//! over `tests/check.rs` measures it against the test limits as the run
//! over its package does. A path from outside the analysis root may pass
//! through a `src` above the package (`~/src/proj/tests/check.rs`): there
//! only a `tests/` directly in a `src/` is a module of the crate.

use super::{assert_classification, ClassifyCase};

const CASES: &[ClassifyCase] = &[
    (
        "a lone integration test",
        &[("tests/check.rs", "fn helper() {}")],
        &["tests/check.rs"],
        &[],
    ),
    (
        "a lone integration test of a workspace member",
        &[("crates/demo/tests/check.rs", "fn helper() {}")],
        &["crates/demo/tests/check.rs"],
        &[],
    ),
    (
        "a lone module of a test crate",
        &[("tests/support/mod.rs", "fn helper() {}")],
        &["tests/support/mod.rs"],
        &[],
    ),
    (
        "a lone integration test in a checkout under a `src` directory",
        &[("/home/me/src/proj/tests/check.rs", "fn helper() {}")],
        &["/home/me/src/proj/tests/check.rs"],
        &[],
    ),
    (
        "a lone integration test named from a sibling under `src`",
        &[("../../src/proj/tests/check.rs", "fn helper() {}")],
        &["../../src/proj/tests/check.rs"],
        &[],
    ),
    (
        "a lone `tests` module of a crate named by an absolute path",
        &[("/home/me/proj/src/tests/check.rs", "fn helper() {}")],
        &[],
        &["/home/me/proj/src/tests/check.rs"],
    ),
    (
        "a lone `tests` module inside `src` is an ordinary module",
        &[("src/tests/check.rs", "fn helper() {}")],
        &[],
        &["src/tests/check.rs"],
    ),
    (
        "with a crate root known, the root decides as before",
        &[
            ("src/lib.rs", ""),
            ("fixtures/tests/check.rs", "fn helper() {}"),
        ],
        &[],
        &["fixtures/tests/check.rs"],
    ),
];

#[test]
fn a_tests_directory_counts_where_no_crate_root_says_otherwise() {
    assert_classification(CASES);
}
