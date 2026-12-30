//! Which runs of a report are a function's: one that starts between the
//! first word of its header and its body's `{`, the innermost such span
//! where spans nest. No symbol is read.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::executions::{Declared, Executions};
use crate::adapters::analyzers::tq::llvm_json::{add, FileCoverage};

/// A report of `(line, 1-based column, hits)`, runs at one place added up
/// as the reader adds them.
fn report(runs: &[(usize, usize, u64)]) -> Executions {
    let mut functions = HashMap::new();
    runs.iter().for_each(|(line, column, hits)| {
        let sum = functions.entry((*line, *column)).or_insert(Some(0));
        add(sum, Some(*hits));
    });
    Executions::of(&FileCoverage {
        functions,
        line_hits: HashMap::new(),
        places: Vec::new(),
    })
}

/// A function whose header starts at `line`, 0-based `column`, its body's
/// `{` 20 characters on.
fn at(line: usize, column: usize) -> Declared {
    spanning((line, column), (line, column + 20))
}

/// A function from `start` to its `{` at `body`.
fn spanning(start: (usize, usize), body: (usize, usize)) -> Declared {
    Declared { start, body }
}

#[test]
fn a_run_in_its_header_is_its_own() {
    let runs = report(&[(1, 1, 1)]);
    assert_eq!(runs.runs_of(&[at(1, 0)]), [Some(1)]);
    // A run another line records says nothing.
    let other_line = report(&[(2, 1, 5)]);
    assert_eq!(other_line.runs_of(&[at(9, 0)]), [None]);
}

/// rustc records the line a header starts on, `pub fn` included; the name
/// can stand below it (#89 R3-08).
#[test]
fn a_run_counts_anywhere_in_the_header() {
    let runs = report(&[(1, 1, 0)]);
    let split = spanning((1, 0), (3, 0));
    assert_eq!(runs.runs_of(std::slice::from_ref(&split)), [Some(0)]);
    // `#[async_trait]` records a method at its `{`, also on a line of its own.
    let wrapped = report(&[(3, 1, 1)]);
    assert_eq!(wrapped.runs_of(&[split]), [Some(1)]);
}

/// The instances of a generic function start where it does, as does a
/// trait's default method for each implementing type: they add up, so one
/// that ran makes the function one that ran.
#[test]
fn the_instances_of_a_generic_function_add_up() {
    let runs = report(&[(4, 5, 2), (4, 5, 3)]);
    assert_eq!(runs.runs_of(&[at(4, 4)]), [Some(5)]);
    let default = report(&[(3, 5, 0), (3, 5, 2)]);
    assert_eq!(default.runs_of(&[at(3, 4)]), [Some(2)]);
}

/// A run is a function's where it starts between its header and its body's
/// `{`: `#[async_trait]` and attribute macros that wrap the body leave one
/// at the `{` alone, and a function a macro writes on the header's line is
/// no part of it (#89 R8-03, R8-06).
#[test]
fn a_run_is_placed_by_where_it_starts_alone() {
    let runs = report(&[(3, 33, 0), (4, 1, 1)]);
    let wrapped = spanning((3, 60), (4, 0));
    assert_eq!(runs.runs_of(&[wrapped]), [Some(1)]);
    let two = report(&[(1, 30, 1), (1, 66, 0)]);
    let q = spanning((1, 29), (1, 44));
    let z = spanning((1, 65), (1, 80));
    assert_eq!(two.runs_of(&[q, z]), [Some(1), Some(0)]);
    // A closure in the body starts behind the `{`: no run of the function.
    let closure = report(&[(3, 70, 0)]);
    let one_line = spanning((3, 0), (3, 12));
    assert_eq!(closure.runs_of(&[one_line]), [None]);
}

/// The spans of a file's functions as `(start, {)`, the runs as `(line,
/// 1-based column, hits)`, and what each function gets.
type SpanCase = (
    &'static str,
    &'static [((usize, usize), (usize, usize))],
    &'static [(usize, usize, u64)],
    &'static [Option<u64>],
);

/// Each run goes to the innermost span holding it, and to it alone.
const SPAN_CASES: &[SpanCase] = &[
    // Namesakes on one line are told apart by their column, a run that
    // never happened included (#89 R7).
    (
        "one_line",
        &[((2, 0), (2, 20)), ((2, 30), (2, 50))],
        &[(2, 1, 3), (2, 31, 0), (2, 23, 4)],
        &[Some(3), Some(0)],
    ),
    // An `impl` in the `const` block of a signature puts a function inside
    // the span of another: its run is its own, not the outer one's too
    // (#89 R9-07).
    (
        "innermost",
        &[((2, 0), (2, 50)), ((2, 22), (2, 36))],
        &[(2, 1, 0), (2, 23, 1)],
        &[Some(0), Some(1)],
    ),
    // The functions of a file come in no order of place (those declared in
    // bodies come last): each run still finds its own span.
    (
        "out_of_order",
        &[((1, 0), (1, 20)), ((5, 0), (5, 20)), ((2, 4), (2, 24))],
        &[(1, 1, 1), (5, 1, 2), (2, 5, 3)],
        &[Some(1), Some(2), Some(3)],
    ),
    // A run behind a nested span but inside the outer one is the outer
    // function's: the walk back goes past the nested span (`reach` is the
    // farthest `{` so far, not the last one).
    (
        "behind_a_nested_span",
        &[((1, 0), (3, 0)), ((2, 4), (2, 20))],
        &[(3, 1, 4)],
        &[Some(4), None],
    ),
];

#[test]
fn each_run_goes_to_the_innermost_span_holding_it() {
    for (case, spans, runs, expected) in SPAN_CASES {
        let functions: Vec<Declared> = spans.iter().map(|(s, b)| spanning(*s, *b)).collect();
        assert_eq!(report(runs).runs_of(&functions), *expected, "{case}");
    }
}

/// A run of unknown count in a function's span makes its runs unknown,
/// whatever another run there counts: no zero is made up, and no run.
#[test]
fn a_run_of_unknown_count_leaves_the_function_unmeasured() {
    let functions = HashMap::from([((1, 1), Some(0)), ((1, 5), None)]);
    let runs = Executions::of(&FileCoverage {
        functions,
        line_hits: HashMap::new(),
        places: Vec::new(),
    });
    assert_eq!(runs.runs_of(&[at(1, 0)]), [None]);
}
