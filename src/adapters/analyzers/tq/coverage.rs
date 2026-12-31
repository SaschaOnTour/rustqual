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
/// expansion does with the code there is not seen; where the code may
/// have left early (`Begun`, `Entered`) only a zero. The places come in the order
/// opposite to the code's, so once one began, a zero further on is code
/// that must have run: another code's count, which says nothing.
/// Operation: a walk over the places.
fn ran_by_places(file: &FileCoverage, asks: &[Ask]) -> Option<bool> {
    let mut began = false;
    for ask in asks {
        match answer(file, ask) {
            Answer::Ran => return Some(true),
            Answer::Never => return (!began).then_some(false),
            Answer::Began => began = true,
            Answer::Silent => {}
        }
    }
    None
}

/// What one place says about the code there.
enum Answer {
    /// It ran.
    Ran,
    /// It never ran.
    Never,
    /// It began, and may have left early.
    Began,
    /// Nothing.
    Silent,
}

/// What the report says at one place (`asks` hold 0-based columns, the
/// report 1-based ones).
/// Operation: a lookup per kind of place.
fn answer(file: &FileCoverage, ask: &Ask) -> Answer {
    let counted = |(line, column): (usize, usize)| file.count_at((line, column + 1));
    let ran_within = |(line, column): (usize, usize), (to_line, to_column): (usize, usize)| {
        file.runs_within((line, column + 1), (to_line, to_column + 1))
    };
    match *ask {
        Ask::At(place) => match counted(place) {
            Some(0) => Answer::Never,
            Some(_) => Answer::Ran,
            None => Answer::Silent,
        },
        Ask::Begun(place) => match counted(place) {
            Some(0) => Answer::Never,
            Some(_) => Answer::Began,
            None => Answer::Silent,
        },
        Ask::Within(from, to) if ran_within(from, to) => Answer::Ran,
        Ask::Entered(from, to) if ran_within(from, to) => Answer::Began,
        Ask::Within(..) | Ask::Entered(..) => Answer::Silent,
    }
}
