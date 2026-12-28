//! A run over one file has no crate root in its set to ask, so
//! nothing says whether a `tests/` directory belongs to a package. A file in
//! one outside of a `src/` is taken for an integration test then, so a run
//! over `tests/check.rs` measures it against the test limits as the run
//! over its package does.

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
