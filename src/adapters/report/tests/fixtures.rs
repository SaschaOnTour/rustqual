//! Fixtures shared across the reporter test modules (including the ones that
//! live next to their reporter, such as `html/tests/`).

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::report::test_support::{make_result, violation};
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};

/// A `FunctionRecord` at `file:line` with every optional or numeric field
/// empty. Tests needing another field set it with struct-update syntax.
pub(crate) fn function_record(
    file: &str,
    line: usize,
    qualified_name: &str,
    classification: FunctionClassification,
) -> FunctionRecord {
    FunctionRecord {
        has_receiver: false,
        name: qualified_name.into(),
        file: file.into(),
        line,
        column: 0,
        qualified_name: qualified_name.into(),
        parent_type: None,
        classification,
        severity: None,
        complexity: None,
        limits: Default::default(),
        parameter_count: 0,
        own_calls: vec![],
        local_calls: vec![],
        enclosing: None,
        is_trait_impl: false,
        effort_score: None,
        iosp_suppressed: false,
    }
}

/// A suppressed `if` + own-call violation named `suppressed_fn`.
pub(crate) fn suppressed_violation(call_name: &str) -> FunctionAnalysis {
    let mut func = make_result("suppressed_fn", violation("if", call_name));
    func.iosp_suppressed = true;
    func
}
