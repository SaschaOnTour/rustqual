//! JSON per-function violation-location tests. `violation_locations` attaches
//! an IOSP finding's logic/call locations to a function record only when both
//! file AND line match — pins the `file == … && line == …` lookup.
use super::*;
use crate::adapters::report::tests::fixtures::function_record;
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::domain::findings::{IospFinding, LogicLocation};
use crate::domain::{AnalysisData, AnalysisFindings, Finding, Severity};
use crate::report::{AnalysisResult, Summary};

fn finding_at(file: &str, line: usize) -> Finding {
    Finding {
        file: file.into(),
        line,
        column: None,
        rule_id: "iosp/violation".into(),
        message: "m".into(),
        severity: Severity::High,
        suppressed: false,
    }
}

fn violation_record(file: &str, line: usize, name: &str) -> FunctionRecord {
    FunctionRecord {
        severity: Some(Severity::High),
        ..function_record(file, line, name, FunctionClassification::Violation)
    }
}

/// The json entry of `viol`, named at test.rs:5, column 0, beside an IOSP
/// finding about the function named at `line`:`column`.
fn function_entry(line: usize, column: usize) -> serde_json::Value {
    let iosp = IospFinding {
        function_at: crate::domain::FunctionPlace::new("test.rs", line, column),
        function: "viol".into(),
        common: finding_at("test.rs", line),
        logic_locations: vec![LogicLocation {
            kind: "if".into(),
            line: 1,
        }],
        call_locations: vec![],
        effort_score: None,
    };
    let analysis = AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            iosp: vec![iosp],
            ..Default::default()
        },
        data: AnalysisData {
            functions: vec![violation_record("test.rs", 5, "viol")],
            ..Default::default()
        },
    };
    function_named(&json_value(&analysis), "viol").clone()
}

#[test]
fn violation_locations_attach_only_to_the_function_named_there() {
    // The finding is about the function named where `viol`'s name stands:
    // its logic location is attached.
    let matched = function_entry(5, 0);
    assert_eq!(
        matched["logic"].as_array().map(Vec::len),
        Some(1),
        "its own finding attaches logic: {matched}"
    );
    // A function named on another line, or at another column of the same
    // line (two functions can share a line): no attachment.
    for (line, column) in [(99, 0), (5, 30)] {
        let other = function_entry(line, column);
        assert!(
            other["logic"].as_array().is_none_or(|a| a.is_empty()),
            "another function's finding → no logic locations: {other}"
        );
    }
}
