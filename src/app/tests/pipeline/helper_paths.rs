//! `[tests] helper_paths`: code there is checked like production code, its
//! items behave as if marked `qual:test_helper`, and what it uses counts as
//! used by tests.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::{DryFindingKind, OrphanSuppression};

pub(super) fn analysed(
    files: &[(&str, &str)],
    helper_paths: &[&str],
) -> crate::report::AnalysisResult {
    let parsed = files
        .iter()
        .map(|(path, code)| {
            (
                path.to_string(),
                code.to_string(),
                syn::parse_file(code).unwrap(),
            )
        })
        .collect();
    let mut config = Config::default();
    config.tests.helper_paths = helper_paths.iter().map(|p| p.to_string()).collect();
    config.compile();
    run_analysis(parsed, &config)
}

const FILES: &[(&str, &str)] = &[
    (
        "src/lib.rs",
        "pub fn run() { used_by_both(); }\n\
         pub fn used_by_helper() {}\n\
         pub fn used_by_both() {}\n\
         pub struct Built;\n",
    ),
    (
        "crates/support/src/lib.rs",
        "pub fn fixture() -> app::Built { app::used_by_helper(); app::used_by_both(); app::Built }\n\
         pub fn unused_fixture() {}\n\
         pub fn scaled(x: u32) -> u32 { if x > 1 { x * 4200 } else { 0 } }\n",
    ),
    (
        "tests/it.rs",
        "#[test] fn t() { support::fixture(); assert_eq!(support::scaled(2), 8400); }",
    ),
];

fn dead(result: &crate::report::AnalysisResult) -> Vec<(String, DryFindingKind)> {
    let mut found: Vec<(String, DryFindingKind)> = result
        .findings
        .dry
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                DryFindingKind::DeadCodeUncalled
                    | DryFindingKind::DeadCodeTestOnly
                    | DryFindingKind::DeadTypeUnused
                    | DryFindingKind::DeadTypeTestOnly
            )
        })
        .map(|f| (f.common.message.clone(), f.kind))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn names(found: &[(String, DryFindingKind)], kind: DryFindingKind) -> Vec<String> {
    let mut names: Vec<String> = found
        .iter()
        .filter(|(_, k)| *k == kind)
        .map(|(m, _)| m.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn what_only_a_helper_uses_is_test_only() {
    // Without the setting the helper crate is production code: what it uses
    // is used, and the helper itself is what only tests call.
    let without = dead(&analysed(FILES, &[]));
    let test_only = names(&without, DryFindingKind::DeadCodeTestOnly);
    assert!(
        !test_only.iter().any(|m| m.contains("used_by_helper")),
        "{without:?}"
    );
    assert!(
        test_only.iter().any(|m| m.contains("fixture")),
        "{without:?}"
    );
    let with = dead(&analysed(FILES, &["crates/support/**"]));
    let test_only = names(&with, DryFindingKind::DeadCodeTestOnly);
    assert!(
        test_only.iter().any(|m| m.contains("used_by_helper")),
        "{with:?}"
    );
    assert!(
        !test_only.iter().any(|m| m.contains("used_by_both")),
        "{with:?}"
    );
    assert!(!test_only.iter().any(|m| m.contains("fixture")), "{with:?}");
    let types = names(&with, DryFindingKind::DeadTypeTestOnly);
    assert!(types.iter().any(|m| m.contains("Built")), "{with:?}");
}

#[test]
fn a_helper_nothing_uses_is_still_dead() {
    let with = dead(&analysed(FILES, &["crates/support/**"]));
    let uncalled = names(&with, DryFindingKind::DeadCodeUncalled);
    assert!(
        uncalled.iter().any(|m| m.contains("unused_fixture")),
        "{with:?}"
    );
    assert!(
        !uncalled
            .iter()
            .any(|m| m.contains("fixture") && !m.contains("unused")),
        "{with:?}"
    );
}

#[test]
fn a_helper_is_checked_like_production_code() {
    let with = analysed(FILES, &["crates/support/**"]);
    let magic = with.findings.complexity.iter();
    let magic: Vec<_> = magic
        .filter(|f| f.common.file.starts_with("crates/support"))
        .collect();
    assert!(
        !magic.is_empty(),
        "the magic number of `scaled` is reported"
    );
}

#[test]
fn a_test_helper_marker_in_helper_paths_changes_nothing() {
    let files = [
        ("src/lib.rs", "pub fn run() {}\n"),
        (
            "crates/support/src/lib.rs",
            "// qual:test_helper\npub fn fixture() {}\n",
        ),
        (
            "tests/it.rs",
            "#[test] fn t() { support::fixture(); assert!(true); }",
        ),
    ];
    let with = analysed(&files, &["crates/support/**"]);
    let said = |o: &OrphanSuppression| o.reason.clone().unwrap_or_default();
    let orphans: Vec<String> = with.findings.orphan_suppressions.iter().map(said).collect();
    assert_eq!(orphans.len(), 1, "{orphans:?}");
    assert!(orphans[0].contains("helper_paths"), "{orphans:?}");
}

#[test]
fn a_helper_type_only_tests_use_is_no_finding() {
    let files = [
        ("src/lib.rs", "// qual:api\npub fn run() {}\n"),
        (
            "crates/support/src/lib.rs",
            "pub struct Setup { pub size: u8 }\npub struct UnusedSetup;\n",
        ),
        (
            "tests/it.rs",
            "#[test] fn t() { let s = support::Setup { size: 1 }; assert_eq!(s.size, 1); }",
        ),
    ];
    let types = |found: &[(String, DryFindingKind)], kind| names(found, kind).join("\n");
    let without = dead(&analysed(&files, &[]));
    assert!(
        types(&without, DryFindingKind::DeadTypeTestOnly).contains("Setup"),
        "{without:?}"
    );
    let with = dead(&analysed(&files, &["crates/support/**"]));
    let test_only = types(&with, DryFindingKind::DeadTypeTestOnly);
    assert!(test_only.is_empty(), "{with:?}");
    let unused = types(&with, DryFindingKind::DeadTypeUnused);
    assert!(
        unused.contains("UnusedSetup") && !unused.contains(" Setup"),
        "{with:?}"
    );
    let fields = analysed(&files, &["crates/support/**"])
        .summary
        .unread_field_warnings;
    assert_eq!(fields, 0);
}

#[test]
fn a_production_field_only_a_helper_reads_is_test_only() {
    let files = [
        (
            "src/lib.rs",
            "pub struct Conf { pub size: u8, pub kept: u8 }\n\
             pub fn make() -> Conf { Conf { size: 1, kept: 2 } }\n\
             pub fn run() -> u8 { make().kept }\n",
        ),
        (
            "crates/support/src/lib.rs",
            "pub fn size() -> u8 { app::make().size }\n",
        ),
        (
            "tests/it.rs",
            "#[test] fn t() { assert_eq!(support::size(), 1); }",
        ),
    ];
    let fields = |helper_paths: &[&str]| {
        let result = analysed(&files, helper_paths);
        let kinds = result.findings.dry.iter();
        let kinds = kinds.filter(|f| {
            matches!(
                f.kind,
                DryFindingKind::FieldUnread | DryFindingKind::FieldTestOnly
            )
        });
        kinds.map(|f| f.kind).collect::<Vec<_>>()
    };
    assert_eq!(fields(&[]), []);
    assert_eq!(
        fields(&["crates/support/**"]),
        [DryFindingKind::FieldTestOnly]
    );
}
