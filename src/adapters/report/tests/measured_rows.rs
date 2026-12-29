//! The flat rows `ai`, `ai-json` and `sarif` carry besides the findings.

use crate::adapters::report::measured_rows::function_rows;
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};

fn record(name: &str, iosp_suppressed: bool) -> FunctionRecord {
    FunctionRecord {
        has_receiver: false,
        name: name.into(),
        file: "src/lib.rs".into(),
        line: 1,
        column: 0,
        qualified_name: name.into(),
        parent_type: None,
        classification: FunctionClassification::Violation,
        severity: None,
        complexity: None,
        limits: Default::default(),
        parameter_count: 0,
        own_calls: vec![],
        local_calls: vec![],
        enclosing: None,
        is_trait_impl: false,
        effort_score: None,
        iosp_suppressed,
    }
}

/// A violation `qual:allow(iosp)` excuses says so on its row, as `json`'s
/// `suppressed` does: the class alone reads as an open violation.
#[test]
fn a_row_says_whether_its_iosp_violation_is_excused() {
    let rows = function_rows(&[record("excused", true), record("open", false)]);
    assert_eq!(rows[0]["iosp_allowed"], true);
    assert_eq!(rows[1]["iosp_allowed"], false);
}
