//! A run over one file has no crate root in its set to ask, so nothing says
//! whether a `tests/` directory belongs to a package. The path alone cannot
//! tell (a package may sit under a `tests/` directory, a module may be
//! called `tests`), so such a file is measured as production code: more
//! findings, fewer only where `[tests]` is stricter than production. A
//! `#![cfg(test)]` in the file itself is seen.

use super::{assert_classification, ClassifyCase};

const CASES: &[ClassifyCase] = &[
    (
        "a lone integration test is not known as one, known limit",
        &[("tests/check.rs", "fn helper() {}")],
        &[],
        &["tests/check.rs"],
    ),
    (
        "a lone file that says so itself is test code",
        &[("tests/check.rs", "#![cfg(test)]\nfn helper() {}")],
        &["tests/check.rs"],
        &[],
    ),
];

#[test]
fn a_lone_file_is_test_code_only_if_it_says_so() {
    assert_classification(CASES);
}
