//! HTML IOSP section: the violation-row filter (`!suppressed && classification
//! == Violation`) and the finding↔function join (where the name stands).
use crate::adapters::report::tests::fixtures::function_record;
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::report::html::iosp::{build_iosp_data_view, format_iosp_section};
use crate::report::html::views::{HtmlIospFindingRow, HtmlIospView};
use crate::report::Summary;

fn record(classification: FunctionClassification, suppressed: bool) -> FunctionRecord {
    FunctionRecord {
        name: "f".into(),
        severity: Some(crate::domain::Severity::High),
        iosp_suppressed: suppressed,
        ..function_record("a.rs", 5, "viol_fn", classification)
    }
}

#[test]
fn build_iosp_data_view_keeps_only_unsuppressed_violations() {
    // Operation (non-violation) and suppressed violation rows are dropped; pins
    // `!suppressed && classification == Violation`.
    assert!(
        build_iosp_data_view(&[record(FunctionClassification::Operation, false)])
            .violations
            .is_empty(),
        "non-violation excluded"
    );
    assert!(
        build_iosp_data_view(&[record(FunctionClassification::Violation, true)])
            .violations
            .is_empty(),
        "suppressed violation excluded"
    );
    assert_eq!(
        build_iosp_data_view(&[record(FunctionClassification::Violation, false)])
            .violations
            .len(),
        1,
        "unsuppressed violation kept"
    );
}

/// The IOSP section with one violation row (`viol_fn`, its name at a.rs:5,
/// column 0) and one finding of the function named at `file:line:column`.
fn joined(file: &str, line: usize, column: usize) -> String {
    let data = build_iosp_data_view(&[record(FunctionClassification::Violation, false)]);
    let findings = HtmlIospView {
        findings: vec![HtmlIospFindingRow {
            function_at: crate::domain::FunctionPlace::new(file, line, column),
            logic_summary: "LOGIC_MARKER".into(),
            call_summary: "CALL_MARKER".into(),
        }],
    };
    let summary = Summary {
        violations: 1,
        ..Default::default()
    };
    format_iosp_section(&findings, &data, &summary)
}

#[test]
fn iosp_section_join_requires_exact_file_line_and_column() {
    // The violation row is `viol_fn` at a.rs:5: its own finding joins; one
    // that differs in line, file or column does not, leaving the cells empty.
    let html = joined("a.rs", 5, 0);
    assert!(
        html.contains("LOGIC_MARKER"),
        "its own finding joins: {html}"
    );
    for (file, line, column) in [("a.rs", 99, 0), ("b.rs", 5, 0), ("a.rs", 5, 7)] {
        let html = joined(file, line, column);
        assert!(html.contains("viol_fn"), "violation row rendered: {html}");
        assert!(
            !html.contains("LOGIC_MARKER"),
            "{file}:{line}:{column} must not join: {html}"
        );
    }
}
