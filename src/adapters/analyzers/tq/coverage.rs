use std::collections::HashMap;

use crate::adapters::analyzers::iosp::FunctionAnalysis;

use super::executions::runs_by_place;
use super::lcov::LcovFileData;
use super::{TqWarning, TqWarningKind};

/// Detect production functions with 0 execution count in LCOV data (TQ-004).
/// `llvm-cov` writes one mangled symbol per monomorphisation; `runs_by_place`
/// gathers them per function, told apart from its namesakes.
/// Operation: filter over the measured runs, own call in the closure.
pub(crate) fn detect_uncovered_functions(
    all_results: &[FunctionAnalysis],
    lcov_data: &HashMap<String, LcovFileData>,
) -> Vec<TqWarning> {
    let runs = runs_by_place(all_results, lcov_data);
    all_results
        .iter()
        .filter(|fa| !fa.is_test)
        .filter(|fa| runs.get(&(fa.file.clone(), fa.line, fa.column)) == Some(&0))
        .map(|fa| TqWarning {
            file: fa.file.clone(),
            line: fa.line,
            column: fa.column,
            function_name: fa.name.clone(),
            kind: TqWarningKind::Uncovered,
            suppressed: false,
        })
        .collect()
}

/// Detect logic occurrences at uncovered lines (TQ-005).
/// Operation: cross-references logic occurrences with LCOV line hits.
pub(crate) fn detect_untested_logic(
    all_results: &[FunctionAnalysis],
    lcov_data: &HashMap<String, LcovFileData>,
) -> Vec<TqWarning> {
    let runs = runs_by_place(all_results, lcov_data);
    all_results
        .iter()
        .filter(|fa| !fa.is_test)
        .filter_map(|fa| {
            let file_data = lcov_data.get(&fa.file)?;
            let complexity = fa.complexity.as_ref()?;
            // Only a function the report has a run of is judged: a line it
            // shares with another function may be that one's alone (one
            // compiled out of the test build has no run). One that never ran
            // ran none of its logic, whatever such a line says.
            let ran = runs.get(&(fa.file.clone(), fa.line, fa.column))?;
            let never_ran = *ran == 0;

            // Collect logic occurrence lines that are uncovered
            let uncovered: Vec<(String, usize)> = complexity
                .logic_occurrences
                .iter()
                .filter(|lo| {
                    never_ran
                        || file_data
                            .line_hits
                            .get(&lo.line)
                            .map(|&count| count == 0)
                            .unwrap_or(false) // skip if line not in LCOV
                })
                .map(|lo| (lo.kind.clone(), lo.line))
                .collect();

            if uncovered.is_empty() {
                return None;
            }

            Some(TqWarning {
                file: fa.file.clone(),
                line: fa.line,
                column: fa.column,
                function_name: fa.name.clone(),
                kind: TqWarningKind::UntestedLogic {
                    uncovered_lines: uncovered,
                },
                suppressed: false,
            })
        })
        .collect()
}
