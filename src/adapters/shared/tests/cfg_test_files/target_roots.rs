//! Every crate root keeps its modules beside it, as `lib.rs` does: a binary
//! under `src/bin/`, and a test, example or bench target. And the files of a
//! `tests/` directory no test target mounts are told apart.

use super::*;
use crate::adapters::shared::cfg_test_files::unmounted_test_files;

const TARGET_ROOT_CASES: &[ClassifyCase] = &[
    (
        "an autobinary's `#[cfg(test)] mod` lives beside it",
        &[
            ("src/main.rs", "fn main() {}"),
            ("src/bin/tool.rs", "fn main() {}\n#[cfg(test)]\nmod checks;"),
            // `src/bin/checks.rs` would be a binary of its own to cargo.
            ("src/bin/checks/mod.rs", "pub fn helper() {}"),
            ("src/bin/tool/checks.rs", "pub fn other() {}"),
        ],
        &["src/bin/checks/mod.rs"],
        &["src/bin/tool/checks.rs"],
    ),
    (
        "an example's `#[cfg(test)] mod` lives beside it",
        &[
            ("src/lib.rs", ""),
            (
                "examples/demo.rs",
                "fn main() {}\n#[cfg(test)]\nmod checks;",
            ),
            ("examples/checks/mod.rs", "pub fn helper() {}"),
            ("examples/demo/checks.rs", "pub fn other() {}"),
        ],
        &["examples/checks/mod.rs"],
        &["examples/demo/checks.rs"],
    ),
];

#[test]
fn a_crate_root_keeps_its_modules_beside_it() {
    assert_classification(TARGET_ROOT_CASES);
}

fn unmounted(files: &[(&str, &str)]) -> Vec<String> {
    let parsed: Vec<(&str, syn::File)> = files
        .iter()
        .map(|(p, c)| (*p, syn::parse_file(c).unwrap()))
        .collect();
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, f)| (*p, f)).collect();
    let mut found: Vec<String> = unmounted_test_files(
        &refs,
        &crate::adapters::shared::crate_roots::CrateRoots::of(refs.iter().map(|(p, _)| *p), None),
    )
    .into_iter()
    .collect();
    found.sort();
    found
}

#[test]
fn files_of_the_tests_folder_no_test_target_mounts_are_unmounted() {
    let found = unmounted(&[
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "mod common;\n#[path = \"shared/extra.rs\"] mod extra;",
        ),
        ("tests/common/mod.rs", "mod deeper;"),
        ("tests/common/deeper.rs", ""),
        ("tests/shared/extra.rs", ""),
        ("tests/suite/main.rs", "mod part;"),
        ("tests/suite/part.rs", ""),
        ("tests/ui/fail.rs", "fn main() {}"),
        ("tests/compile-fail/deep/x.rs", ""),
        ("tests/common/unused.rs", ""),
    ]);
    assert_eq!(
        found,
        [
            "tests/common/unused.rs",
            "tests/compile-fail/deep/x.rs",
            "tests/ui/fail.rs"
        ]
    );
}

#[test]
fn a_tests_folder_of_a_nested_package_is_judged_by_its_own_root() {
    let found = unmounted(&[
        ("crates/a/src/lib.rs", ""),
        ("crates/a/tests/it.rs", "mod common;"),
        ("crates/a/tests/common.rs", ""),
        ("crates/a/tests/ui/fail.rs", ""),
    ]);
    assert_eq!(found, ["crates/a/tests/ui/fail.rs"]);
}

#[test]
fn a_package_inside_a_tests_folder_is_unmounted_whole() {
    // A fixture project of the package's tests, with tests of its own: no
    // target of the package, its tests no more than its library.
    let found = unmounted(&[
        ("src/lib.rs", ""),
        ("tests/it.rs", ""),
        ("tests/fixtures/proj/src/lib.rs", ""),
        ("tests/fixtures/proj/tests/it.rs", "mod common;"),
        ("tests/fixtures/proj/tests/common.rs", ""),
    ]);
    assert_eq!(
        found,
        [
            "tests/fixtures/proj/src/lib.rs",
            "tests/fixtures/proj/tests/common.rs",
            "tests/fixtures/proj/tests/it.rs",
        ]
    );
}

const SHARED_WITH_PRODUCTION: &[ClassifyCase] = &[
    (
        "a file a binary and a test both mount is production",
        &[
            ("src/main.rs", "mod support;\nfn main() { support::go() }"),
            (
                "src/support.rs",
                "pub fn go() { probe::real() }\nmod probe;",
            ),
            ("src/support/probe.rs", "pub fn real() {}"),
            ("src/probe.rs", "pub fn real() {}"),
            (
                "tests/suite.rs",
                "#[path = \"../src/support.rs\"]\nmod support;\n#[test] fn t() { support::go() }",
            ),
        ],
        &["tests/suite.rs"],
        &["src/support.rs", "src/support/probe.rs"],
    ),
    (
        "the root of a binary a test mounts is production, and what it mounts",
        &[
            ("src/lib.rs", "pub fn real() {}"),
            ("src/main.rs", "mod cli;\nfn main() { probe::real() }"),
            ("src/cli.rs", "pub fn run() {}"),
            (
                "tests/it.rs",
                "#[path = \"../src/main.rs\"]\nmod app;\n#[test] fn t() { probe::real() }",
            ),
        ],
        &["tests/it.rs"],
        &["src/main.rs", "src/cli.rs"],
    ),
    (
        "the root of a fixture package only another package's test mounts is test code",
        &[
            (
                "src/lib.rs",
                "#[cfg(test)]\n#[path = \"../testdata/pkg/src/lib.rs\"]\nmod fixture;",
            ),
            ("testdata/pkg/src/lib.rs", "pub fn make() {}"),
        ],
        &["testdata/pkg/src/lib.rs"],
        &["src/lib.rs"],
    ),
    (
        "a file only a test build's `#[path]` names is test code",
        &[
            ("src/lib.rs", "#[cfg_attr(test, path = \"checks.rs\")]\nmod real;"),
            ("src/real.rs", "pub fn go() {}"),
            ("src/checks.rs", "pub fn probe() {}"),
        ],
        &["src/checks.rs"],
        &["src/real.rs"],
    ),
    (
        "behind a `#[cfg(test)]` of the binary it stays test code",
        &[
            ("src/main.rs", "#[cfg(test)]\nmod support;\nfn main() {}"),
            ("src/support.rs", "mod probe;"),
            ("src/support/probe.rs", "pub fn real() {}"),
        ],
        &["src/support.rs", "src/support/probe.rs"],
        &[],
    ),
    (
        "a file a bench and a test mount stays test code",
        &[
            ("src/lib.rs", ""),
            (
                "benches/speed.rs",
                "#[path = \"../tests/common/mod.rs\"]\nmod common;\nfn main() {}",
            ),
            ("tests/common/mod.rs", "pub fn fixture() {}"),
            (
                "tests/it.rs",
                "mod common;\n#[test] fn t() { common::fixture() }",
            ),
        ],
        &["tests/common/mod.rs", "tests/it.rs"],
        &[],
    ),
    (
        "a file an example and a test mount is production",
        &[
            ("src/lib.rs", ""),
            ("examples/demo.rs", "#[path = \"../tests/common/mod.rs\"]\nmod common;\nfn main() { common::fixture() }"),
            ("tests/common/mod.rs", "pub fn fixture() {}"),
            ("tests/it.rs", "mod common;\n#[test] fn t() { common::fixture() }"),
        ],
        &["tests/it.rs"],
        &["tests/common/mod.rs"],
    ),
    (
        "a file that says `#![cfg(test)]` stays test code",
        &[
            ("src/lib.rs", "mod checks;"),
            ("src/checks.rs", "#![cfg(test)]\nmod deeper;"),
            ("src/checks/deeper.rs", "pub fn real() {}"),
        ],
        &["src/checks.rs", "src/checks/deeper.rs"],
        &[],
    ),
];

#[test]
fn a_file_production_mounts_is_production_whatever_a_test_mounts() {
    assert_classification(SHARED_WITH_PRODUCTION);
}
