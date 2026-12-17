//! End to end: what a function used only as a value means for dead code,
//! TQ-003 and the stale-marker check, which read the same names differently.

use super::analysed_as;
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::{DryFindingKind, TqFindingKind};
use crate::report::AnalysisResult;

/// The DRY-002 and TQ-003 findings, as `(dead, untested)` line numbers.
fn dead_and_untested(analysis: &AnalysisResult) -> (Vec<usize>, Vec<usize>) {
    let dead = analysis
        .findings
        .dry
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly
            )
        })
        .map(|f| f.common.line)
        .collect();
    let untested = analysis
        .findings
        .test_quality
        .iter()
        .filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.common.line)
        .collect();
    (dead, untested)
}

#[test]
fn a_function_tests_run_through_a_table_is_neither_dead_nor_untested() {
    // `run` is tested and calls `work` through `TABLE`. The call graph has no
    // edge through a static, so counting the table as a production call would
    // report `work` as untested.
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nstatic TABLE: [fn() -> u8; 1] = [work];\n\
         fn run() -> u8 { TABLE[0]() }\nfn main() { run(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { assert_eq!(super::run(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_local_sharing_a_dead_functions_name_leaves_it_dead() {
    // The reason every bare path could not simply count: `config` the local
    // must neither revive `fn config` nor turn the finding into "untested".
    let analysis = analysed_as(
        "src/main.rs",
        "fn config() -> u8 { 1 }\nfn main() { let config = 2; let x = config; drop(x + 1); }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![1], vec![]));
}

#[test]
fn a_test_using_a_function_as_a_value_tests_it() {
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nfn main() { work(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { let f: fn() -> u8 = super::work; assert_eq!(f(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_marker_on_a_function_used_as_a_value_does_not_ask_to_delete_it() {
    // `work` cannot be named from outside, so the marker never applied. But
    // production uses it: "use it or delete it" would be the wrong advice.
    let analysis = analysed_as(
        "src/lib.rs",
        "mod inner {\n// qual:api\npub fn work() -> u8 { 1 }\n}\n\
         pub static TABLE: [fn() -> u8; 1] = [inner::work];",
    );
    let reasons: Vec<&str> = analysis
        .findings
        .orphan_suppressions
        .iter()
        .filter_map(|o| o.reason.as_deref())
        .collect();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(!reasons[0].contains("delete it"), "{reasons:?}");
}

/// `config` is spelled or bound here, never used: the marker on `fn config`
/// keeps its job.
const NOT_A_USE: &[(&str, &str)] = &[
    ("a local", "{ let config = 2; let x = config; x }"),
    (
        "a format argument's name",
        "{ println!(\"{config}\", config = 3); 1 }",
    ),
    (
        "a local inside a block macro",
        "run! { let config = 3; let x = config + 1; x }",
    ),
    ("quoted", "{ let s = stringify!(config + 1); 1 }"),
    (
        "a matches! pattern",
        "{ let b = matches!(o(), (config, _)); 1 }",
    ),
];

#[test]
fn a_name_that_is_no_use_does_not_spend_a_marker() {
    let spent: Vec<&str> = NOT_A_USE
        .iter()
        .filter(|(_, body)| {
            let code = format!(
                "// qual:api\npub fn config() -> u8 {{ 1 }}\npub fn run() -> u8 {{ {body} }}"
            );
            let analysis = analysed_as("src/lib.rs", &code);
            !analysis.findings.orphan_suppressions.is_empty()
        })
        .map(|(label, _)| *label)
        .collect();
    assert!(spent.is_empty(), "reported as spent: {spent:?}");
}

#[test]
fn a_marker_spent_by_a_value_use_says_uses_not_calls() {
    let analysis = analysed_as(
        "src/lib.rs",
        "// qual:api\npub fn work() -> u8 { 1 }\npub static TABLE: [fn() -> u8; 1] = [work];",
    );
    let orphans = &analysis.findings.orphan_suppressions;
    assert_eq!(orphans.len(), 1, "{orphans:?}");
    let reason = orphans[0].reason.as_deref().unwrap_or_default();
    assert!(reason.starts_with("production uses work"), "{reason}");
}

/// A library file and an integration test that puts its functions in a table.
fn analysed_with_integration_test(lib: &str, table: &str) -> AnalysisResult {
    let test = format!(
        "static TABLE: &[fn() -> u8] = &[{table}];\n#[test]\nfn t() {{ assert_eq!(TABLE[0](), 1); }}"
    );
    let parsed = [("src/lib.rs", lib), ("tests/it.rs", test.as_str())]
        .map(|(path, code)| {
            let syntax = syn::parse_file(code).unwrap();
            (path.to_string(), code.to_string(), syntax)
        })
        .to_vec();
    run_analysis(parsed, &Config::default())
}

#[test]
fn a_table_in_an_integration_test_is_a_test_use() {
    let analysis = analysed_with_integration_test(
        "pub fn work() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { work() }",
        "krate::work, krate::run",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
    let marked =
        analysed_with_integration_test("// qual:api\npub fn work() -> u8 { 1 }", "krate::work");
    let orphans = &marked.findings.orphan_suppressions;
    assert!(orphans.is_empty(), "{orphans:?}");
}
