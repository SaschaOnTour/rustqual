use std::collections::HashMap;

use crate::adapters::analyzers::iosp::{Ask, EvaluatedLogic, FunctionAnalysis};

use crate::domain::FunctionPlace;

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
/// at the places they are evaluated, their lines where it counts no places.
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
            let uncovered: Vec<(String, usize)> = complexity
                .logic_occurrences
                .iter()
                .filter(|lo| never_ran || logic_ran(file_data, lo) == Some(false))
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

/// The functions that ran, though the report does not say of some of their
/// logic whether it did: TQ-005 could find nothing there, so a marker for
/// untested logic there is no more judged than one without a report.
/// Operation: a filter over the functions that ran.
pub(crate) fn undecided_logic(
    all_results: &[FunctionAnalysis],
    report: &HashMap<String, FileCoverage>,
    runs: &HashMap<Place, u64>,
) -> Vec<FunctionPlace> {
    all_results
        .iter()
        .filter(|fa| !fa.is_test)
        .filter(|fa| {
            runs.get(&(fa.file.clone(), fa.line, fa.column))
                .is_some_and(|ran| *ran > 0)
        })
        .filter(|fa| {
            let file_data = report.get(&fa.file);
            let logic = fa.complexity.iter().flat_map(|c| &c.logic_occurrences);
            let mut verdicts = logic.map(|lo| file_data.and_then(|file| logic_ran(file, lo)));
            verdicts.any(|ran| ran.is_none())
        })
        .map(|fa| FunctionPlace::new(&fa.file, fa.line, fa.column))
        .collect()
}

/// Whether a piece of logic ran: where the code it waits for ran (a branch
/// on a line that did). Where the report counts places but none of those
/// asked, nothing is known (`None`): the line's count may be other code's
/// (a branch's zero on the line of an `if`). Only a report without places
/// leaves the line to decide.
/// Operation: the places asked, the line as the fallback.
fn logic_ran(file: &FileCoverage, logic: &EvaluatedLogic) -> Option<bool> {
    let by_line = || match file.places.is_empty() {
        true => file.line_hits.get(&logic.line).map(|count| *count > 0),
        false => None,
    };
    ran_by_places(file, &logic.asks).or_else(by_line)
}

/// Whether a piece of logic ran, by the first of its places the report
/// counts (`asks` hold 0-based columns, the report 1-based ones); `None`
/// where none of them says. Inside a macro only a run counts: what its
/// expansion does with the code there is not seen; before a `?` that may
/// have left early only a zero.
/// Operation: a search over the places.
fn ran_by_places(file: &FileCoverage, asks: &[Ask]) -> Option<bool> {
    asks.iter().find_map(|ask| match *ask {
        Ask::At((line, column)) => file.count_at((line, column + 1)).map(|count| count > 0),
        Ask::Within((line, column), (to_line, to_column)) => file
            .runs_within((line, column + 1), (to_line, to_column + 1))
            .then_some(true),
        Ask::Begun((line, column)) => {
            (file.count_at((line, column + 1)) == Some(0)).then_some(false)
        }
    })
}
