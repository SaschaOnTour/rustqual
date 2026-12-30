//! TQ-005 at the place a piece of logic is evaluated, its line where the
//! report counts no region there.

use super::coverage::{detect_untested_logic, func_with_logic, lib_report};
use crate::adapters::analyzers::iosp::EvaluatedLogic;

/// TQ-005 asks the place a piece of logic is evaluated at first (`func_with_logic`
/// evaluates the `if` of line 11 at its column 0, the report's column 1) and
/// its line only where no region counts that place.
#[test]
fn the_place_of_logic_outranks_its_line() {
    let func = func_with_logic("q", &[("if", 11)]);
    for (places, line, untested) in [
        (vec![((11, 1), Some(0))], 3, true),
        (vec![((11, 1), Some(5))], 0, false),
        (vec![((11, 1), None)], 0, true),
        (vec![((11, 1), None)], 3, false),
        (vec![], 0, true),
    ] {
        let mut report = lib_report(&[(func.line, 1)], &[(11, line)]);
        report.get_mut("src/lib.rs").unwrap().places = places.clone();
        let found = detect_untested_logic(std::slice::from_ref(&func), &report);
        assert_eq!(!found.is_empty(), untested, "{places:?}, line {line}");
    }
}

/// Where the report counts neither the place of a piece of logic nor its
/// line, it says nothing about it (a line of another build): no finding.
#[test]
fn logic_the_report_counts_neither_by_place_nor_by_line_is_not_judged() {
    let func = func_with_logic("q", &[("if", 11)]);
    let report = lib_report(&[(func.line, 1)], &[(10, 1)]);
    let found = detect_untested_logic(&[func], &report);
    assert!(found.is_empty(), "{found:?}");
}

/// The column of a piece of logic is 0-based, the report's 1-based: a `?`
/// behind a one-character operand (`x?`) is asked at `x`, not at the `?`
/// right after it, whose region is the way out that never ran.
#[test]
fn logic_is_asked_at_its_own_column_not_the_next() {
    let func = func_with_logic("q", &[("?", 11)]);
    let mut report = lib_report(&[(func.line, 1)], &[(11, 1)]);
    report.get_mut("src/lib.rs").unwrap().places = vec![((11, 1), Some(1)), ((11, 2), Some(0))];
    let found = detect_untested_logic(&[func], &report);
    assert!(found.is_empty(), "{found:?}");
}

/// Where no region counts its place, logic goes by the line it is shown
/// at, not by the line its evaluation starts on (a `?` below its operand).
#[test]
fn logic_without_a_counted_place_goes_by_the_line_it_is_shown_at() {
    let mut func = func_with_logic("q", &[]);
    func.complexity.as_mut().unwrap().logic_occurrences = vec![EvaluatedLogic {
        kind: "?".to_string(),
        line: 13,
        at: (12, 4),
    }];
    let report = lib_report(&[(func.line, 1)], &[(12, 0), (13, 1)]);
    let found = detect_untested_logic(&[func], &report);
    assert!(found.is_empty(), "{found:?}");
}
