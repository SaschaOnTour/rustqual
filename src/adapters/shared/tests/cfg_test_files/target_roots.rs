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
            ("src/bin/checks.rs", "pub fn helper() {}"),
            ("src/bin/tool/checks.rs", "pub fn other() {}"),
        ],
        &["src/bin/checks.rs"],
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
            ("examples/checks.rs", "pub fn helper() {}"),
            ("examples/demo/checks.rs", "pub fn other() {}"),
        ],
        &["examples/checks.rs"],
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
    let mut found: Vec<String> = unmounted_test_files(&refs).into_iter().collect();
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
