use std::collections::HashMap;

use crate::adapters::analyzers::iosp::{Ask, EvaluatedLogic, FunctionAnalysis};

use super::executions::Place;
use super::llvm_json::FileCoverage;
use super::{TqWarning, TqWarningKind};

/// Detect production functions with 0 execution count (TQ-004). `runs` is
/// `executions::runs_by_place`: every monomorphisation of a function gathered
/// to it, told apart from its namesakes.
/// Operation: filter over the measured runs.
pub(crate) fn detect_uncovered_functions(
    all_results: &[FunctionAnalysis],
    runs: &HashMap<Place, u64>,
) -> Vec<TqWarning> {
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

/// Detect logic that never ran in a function that did (TQ-005).
/// Operation: cross-references logic occurrences with the report's counts
/// at the places they are evaluated, their lines where it has none.
pub(crate) fn detect_untested_logic(
    all_results: &[FunctionAnalysis],
    report: &HashMap<String, FileCoverage>,
    runs: &HashMap<Place, u64>,
) -> Vec<TqWarning> {
    all_results
        .iter()
        .filter(|fa| !fa.is_test)
        .filter_map(|fa| {
            let file_data = report.get(&fa.file)?;
            let complexity = fa.complexity.as_ref()?;
            // Only a function the report has a run of is judged: a line it
            // shares with another function may be that one's alone (one
            // compiled out of the test build has no run). One that never ran
            // ran none of its logic, whatever such a line says.
            let ran = runs.get(&(fa.file.clone(), fa.line, fa.column))?;
            let never_ran = *ran == 0;

            // Logic is untested where the code it waits for never ran (a
            // branch on a line that did); where no place says, where its
            // line never ran; a line the report has not says nothing.
            let never = |lo: &&EvaluatedLogic| match ran_by_places(file_data, &lo.asks) {
                Some(ran) => !ran,
                None => file_data.line_hits.get(&lo.line) == Some(&0),
            };
            let uncovered: Vec<(String, usize)> = complexity
                .logic_occurrences
                .iter()
                .filter(|lo| never_ran || never(lo))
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

/// Whether a piece of logic ran, by the first of its places the report
/// counts (`asks` hold 0-based columns, the report 1-based ones); `None`
/// where none of them says. Inside a macro only a run counts: what its
/// expansion does with the code there is not seen.
/// Operation: a search over the places.
fn ran_by_places(file: &FileCoverage, asks: &[Ask]) -> Option<bool> {
    asks.iter().find_map(|ask| match *ask {
        Ask::At((line, column)) => file.count_at((line, column + 1)).map(|count| count > 0),
        Ask::Within((line, column), (to_line, to_column)) => file
            .runs_within((line, column + 1), (to_line, to_column + 1))
            .then_some(true),
    })
}
