//! What the warnings about a coverage report say.

use crate::adapters::analyzers::tq::CoverageUse;
use crate::app::pipeline::coverage_warnings;

fn used(answer: Result<bool, String>, stale: &[&str]) -> CoverageUse {
    CoverageUse {
        path: "coverage.json".into(),
        answer,
        stale: stale.iter().map(|s| s.to_string()).collect(),
        measured: Vec::new(),
        undecided: Vec::new(),
    }
}

#[test]
fn a_report_that_cannot_be_read_says_why() {
    let broken = Err("a JSON export that does not parse: EOF".to_string());
    let warnings = coverage_warnings(&used(broken, &[]));
    let [warning] = warnings.as_slice() else {
        panic!("{warnings:?}")
    };
    assert!(warning.contains("coverage.json"), "{warning}");
    assert!(warning.contains("EOF"), "{warning}");
}

#[test]
fn a_report_that_measures_nothing_says_so() {
    let warnings = coverage_warnings(&used(Ok(false), &[]));
    let [warning] = warnings.as_slice() else {
        panic!("{warnings:?}")
    };
    assert!(
        warning.contains("measures none of the analysed functions"),
        "{warning}"
    );
}

#[test]
fn files_changed_after_the_report_are_named() {
    let warnings = coverage_warnings(&used(Ok(true), &["src/a.rs", "src/b.rs"]));
    let [warning] = warnings.as_slice() else {
        panic!("{warnings:?}")
    };
    assert!(
        warning.contains("src/a.rs, src/b.rs changed after"),
        "{warning}"
    );
    assert!(warning.contains("run the coverage again"), "{warning}");
}

#[test]
fn a_measuring_report_is_not_warned_about() {
    assert_eq!(
        coverage_warnings(&used(Ok(true), &[])),
        Vec::<String>::new()
    );
}

/// Where the files were left out as changed, the report did measure them,
/// only not as they are now.
#[test]
fn a_report_of_changed_files_only_says_so() {
    let warnings = coverage_warnings(&used(Ok(false), &["src/a.rs"]));
    let [unused, changed] = warnings.as_slice() else {
        panic!("{warnings:?}")
    };
    let said = "measures none of the analysed functions as they are now";
    assert!(unused.contains(said), "{unused}");
    assert!(changed.contains("src/a.rs changed after"), "{changed}");
}
