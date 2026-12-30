//! TQ-005 at the place a piece of logic is evaluated, its line where the
//! report counts no region there.

use super::coverage::{detect_untested_logic, func_with_logic, lib_report};
use crate::adapters::analyzers::iosp::{Ask, EvaluatedLogic};

/// TQ-005 asks the place a piece of logic is evaluated at first (`func_with_logic`
/// evaluates the `if` of line 11 at its column 0, the report's column 1);
/// where the report counts places but not that one, nothing is known, and
/// only a report without places leaves the line to decide.
#[test]
fn the_place_of_logic_outranks_its_line() {
    let func = func_with_logic("q", &[("if", 11)]);
    for (places, line, untested) in [
        (vec![((11, 1), Some(0))], 3, true),
        (vec![((11, 1), Some(5))], 0, false),
        (vec![((11, 1), None)], 0, false),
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
        asks: vec![Ask::At((12, 4))],
    }];
    let report = lib_report(&[(func.line, 1)], &[(12, 0), (13, 1)]);
    let found = detect_untested_logic(&[func], &report);
    assert!(found.is_empty(), "{found:?}");
}

/// `q` with one `if` on line 11 asked at `asks`, in a report with `places`
/// and line 11 run `line` times: whether TQ-005 reports it.
fn reported(asks: Vec<Ask>, places: Vec<((usize, usize), Option<u64>)>, line: u64) -> bool {
    let mut func = func_with_logic("q", &[]);
    func.complexity.as_mut().unwrap().logic_occurrences = vec![EvaluatedLogic {
        kind: "if".to_string(),
        line: 11,
        asks,
    }];
    let mut report = lib_report(&[(func.line, 1)], &[(11, line)]);
    report.get_mut("src/lib.rs").unwrap().places = places;
    !detect_untested_logic(&[func], &report).is_empty()
}

/// The places are asked in order, and the first the report counts decides:
/// the right operand that never ran outranks the left one that did.
#[test]
fn the_first_counted_place_decides() {
    let places = vec![((11, 1), Some(4)), ((11, 6), Some(0))];
    let right_first = vec![Ask::At((11, 5)), Ask::At((11, 0))];
    assert!(reported(right_first, places.clone(), 4));
    let gap = vec![((11, 1), Some(4)), ((11, 6), None)];
    assert!(!reported(vec![Ask::At((11, 5)), Ask::At((11, 0))], gap, 0));
    assert!(!reported(
        vec![Ask::At((11, 0)), Ask::At((11, 5))],
        places,
        4
    ));
}

/// Inside a macro only a run counts: a zero there may be code its expansion
/// never meant to run, so the next place decides; a run there means it ran.
#[test]
fn inside_a_macro_only_a_run_counts() {
    // A zero place behind the macro decides where nothing in it ran.
    let inside = vec![Ask::Within((11, 0), (11, 9)), Ask::At((11, 19))];
    let behind = ((11, 20), Some(0));
    let zero = vec![((11, 4), Some(0)), ((11, 6), None), behind];
    assert!(reported(inside.clone(), zero, 3));
    let ran = vec![((11, 4), Some(0)), ((11, 6), Some(2)), behind];
    assert!(!reported(inside.clone(), ran, 0));
    let after = vec![((11, 10), Some(2)), behind];
    assert!(reported(inside, after, 0));
}

/// A macro's range holds its first character up to its last, as the report
/// counts columns (1-based): a run right before it is no run inside it, a
/// run at its first or last character is.
#[test]
fn a_macro_holds_its_first_and_last_character() {
    // The macro covers 0-based columns 4 to 8, the report's 5 to 9; a zero
    // place behind it decides where nothing in it ran.
    let inside = vec![Ask::Within((11, 4), (11, 9)), Ask::At((11, 19))];
    let ran_at = |column: usize| {
        vec![
            ((11, column), Some(2)),
            ((11, column + 1), None),
            ((11, 20), Some(0)),
        ]
    };
    assert!(reported(inside.clone(), ran_at(4), 0), "right before");
    assert!(
        !reported(inside.clone(), ran_at(5), 0),
        "its first character"
    );
    assert!(
        !reported(inside.clone(), ran_at(9), 0),
        "its last character"
    );
    assert!(reported(inside, ran_at(10), 0), "right behind");
}

/// Where the report counts places but none of those asked, the line's count
/// says nothing: it may be other code's, a branch's zero on the line of an
/// `if` it does not hold (#89 R12-03). Only a report without places at all
/// leaves the line to decide.
#[test]
fn the_line_decides_only_where_the_report_counts_no_places() {
    let asks = || vec![Ask::At((11, 9))];
    let gap_only = vec![((11, 1), Some(0)), ((11, 6), None)];
    assert!(!reported(asks(), gap_only, 0), "a gap at the place");
    assert!(reported(asks(), Vec::new(), 0), "no places: the line");
    let nothing_asked = vec![((11, 1), Some(0))];
    assert!(!reported(Vec::new(), nothing_asked, 0), "no place asked");
}

/// Where an operand that ends in a `?` runs says only that it began, as it
/// may have left early (`f(1, x?)?`): a zero there decides, a run asks the
/// next place, and a gap says nothing (#89 R12-06).
#[test]
fn before_a_question_mark_only_a_zero_decides() {
    // The operand at the report's column 10, the call around it at 5.
    let asks = || vec![Ask::Begun((11, 9)), Ask::At((11, 4))];
    let places = |call, operand| vec![((11, 5), Some(call)), ((11, 10), operand)];
    assert!(reported(asks(), places(4, Some(0)), 3), "a zero decides");
    assert!(!reported(asks(), places(4, Some(2)), 3), "a run asks on");
    assert!(
        reported(asks(), places(0, Some(2)), 3),
        "the next place decides"
    );
    assert!(reported(asks(), places(0, None), 3), "a gap asks on");
    assert!(!reported(asks(), places(4, None), 0), "a gap asks on");
}

/// A function that ran is listed where the report does not say of some of
/// its logic whether it ran; one whose logic is all decided, one that never
/// ran and one without a run are not.
#[test]
fn a_function_with_undecided_logic_is_listed() {
    use crate::adapters::analyzers::tq::coverage::undecided_logic;
    let with = |asks: Vec<Ask>, run: u64| {
        let mut func = func_with_logic("q", &[]);
        func.complexity.as_mut().unwrap().logic_occurrences = vec![EvaluatedLogic {
            kind: "if".to_string(),
            line: 11,
            asks,
        }];
        let mut report = lib_report(&[(func.line, run)], &[(11, 0)]);
        report.get_mut("src/lib.rs").unwrap().places = vec![((11, 1), Some(3)), ((11, 6), None)];
        let runs = crate::adapters::analyzers::tq::executions::runs_by_place(
            std::slice::from_ref(&func),
            &report,
        );
        undecided_logic(&[func], &report, &runs).len()
    };
    assert_eq!(with(vec![Ask::At((11, 5))], 1), 1, "a gap: undecided");
    assert_eq!(with(vec![Ask::At((11, 0))], 1), 0, "a count: decided");
    assert_eq!(
        with(vec![Ask::At((11, 5))], 0),
        0,
        "never ran: all untested"
    );
}
