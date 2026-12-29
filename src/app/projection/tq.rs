//! Test-Quality projection: TqWarning → typed `Vec<TqFinding>`.

use super::FunctionNames;
use crate::adapters::analyzers::tq::{TqAnalysis, TqWarning, TqWarningKind};
use crate::domain::findings::{CoverageEvidence, TqFinding, TqFindingKind};
use crate::domain::{Finding, FunctionPlace, Severity};

const SEV: Severity = Severity::Medium;

/// Project TQ analyzer output into typed TqFinding entries, each naming its
/// function as the analysis does.
pub(crate) fn project_tq(tq: Option<&TqAnalysis>, names: &FunctionNames) -> Vec<TqFinding> {
    let Some(tq) = tq else {
        return Vec::new();
    };
    tq.warnings
        .iter()
        .map(|w| project_warning(w, names))
        .collect()
}

fn project_warning(w: &TqWarning, names: &FunctionNames) -> TqFinding {
    let (rule_id, kind, uncovered_lines, coverage) = match &w.kind {
        TqWarningKind::NoAssertion => (
            "tq/no_assertion",
            TqFindingKind::NoAssertion,
            None,
            CoverageEvidence::NotApplicable,
        ),
        TqWarningKind::NoSut => (
            "tq/no_sut",
            TqFindingKind::NoSut,
            None,
            CoverageEvidence::NotApplicable,
        ),
        TqWarningKind::Untested { measured } => (
            "tq/untested",
            TqFindingKind::Untested,
            None,
            // The one kind where it varies: the other four are constant by
            // construction — TQ-004 and TQ-005 exist only when a report does.
            match measured {
                true => CoverageEvidence::Measured,
                false => CoverageEvidence::CallGraph,
            },
        ),
        TqWarningKind::Uncovered => (
            "tq/uncovered",
            TqFindingKind::Uncovered,
            None,
            CoverageEvidence::Measured,
        ),
        TqWarningKind::UntestedLogic { uncovered_lines } => (
            "tq/untested_logic",
            TqFindingKind::UntestedLogic,
            Some(uncovered_lines.clone()),
            CoverageEvidence::Measured,
        ),
    };
    let function_at = FunctionPlace::new(&w.file, w.line, w.column);
    let function_name = names.of(&function_at, &w.function_name);
    TqFinding {
        common: Finding {
            file: w.file.clone(),
            line: w.line,
            column: Some(w.column),
            rule_id: rule_id.into(),
            message: format!("{rule_id}: {function_name}"),
            severity: SEV,
            suppressed: w.suppressed,
        },
        kind,
        function_name,
        uncovered_lines,
        coverage,
    }
}
