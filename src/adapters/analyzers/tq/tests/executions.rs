//! Which runs of a report are a function's: one that starts between the
//! first word of its header and its body's `{` (a JSON export, whatever its
//! symbol), or one of its name on those lines and on no namesake's (lcov,
//! which gives a line only). Nothing else of a symbol is read back.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::executions::{Declared, Executions};
use crate::adapters::analyzers::tq::lcov::LcovFileData;

/// A report of `(symbol, line, column, hits)`.
fn report(runs: &[(&str, Option<usize>, Option<usize>, u64)]) -> Executions {
    let functions = runs
        .iter()
        .map(|(s, l, c, h)| ((s.to_string(), *l, *c), *h))
        .collect();
    Executions::of(&LcovFileData {
        functions,
        line_hits: HashMap::new(),
    })
}

/// A function whose header starts at `line`, 0-based `column`, its body's
/// `{` 20 characters on.
fn at(line: usize, column: usize) -> Declared {
    Declared {
        start: (line, column),
        body: (line, column + 20),
    }
}

#[test]
fn a_run_of_its_name_in_its_header_is_its_own() {
    let runs = report(&[("_RNvCsaWf28xSKj6K_4Cov46render", Some(1), None, 1)]);
    assert_eq!(runs.of_function("render", &at(1, 0), &[]), Some(1));
    // A trait's default method is recorded for each implementing type.
    let default = report(&[
        ("<_ as probe::Tr>::never", Some(3), None, 0),
        ("<probe::B as probe::Tr>::never", Some(3), None, 2),
    ]);
    assert_eq!(default.of_function("never", &at(3, 4), &[]), Some(2));
    // A run another line records says nothing.
    let other_line = report(&[("probe::q", Some(2), None, 5)]);
    assert_eq!(other_line.of_function("q", &at(9, 0), &[]), None);
}

/// rustc records the line a header starts on, `pub fn` included; the name
/// can stand below it (#89 R3-08).
#[test]
fn a_run_counts_anywhere_in_the_header() {
    let runs = report(&[("probe::q", Some(1), None, 0)]);
    let split = Declared {
        start: (1, 0),
        body: (3, 0),
    };
    assert_eq!(runs.of_function("q", &split, &[]), Some(0));
    // `#[async_trait]` records a method at its `{`, also on a line of its own.
    let wrapped = report(&[("probe::q", Some(3), None, 1)]);
    assert_eq!(wrapped.of_function("q", &split, &[]), Some(1));
}

/// A raw identifier is written without its `r#` in a symbol (#89 R3-09).
#[test]
fn a_raw_identifier_has_its_runs() {
    let runs = report(&[("probe::match", Some(1), None, 0)]);
    assert_eq!(runs.of_function("r#match", &at(1, 0), &[]), Some(0));
}

/// Two reports merged, one with the `FN` line of a symbol and one without:
/// the runs without a line are the function's too, where it has no
/// namesake in the file. With one they could be either's.
#[test]
fn runs_without_a_line_count_only_without_a_namesake() {
    let runs = report(&[
        ("probe::q", Some(1), None, 2),
        ("probe::q", None, None, 3),
        ("probe::other", None, None, 7),
    ]);
    assert_eq!(runs.of_function("q", &at(1, 0), &[]), Some(5));
    assert_eq!(runs.of_function("q", &at(1, 0), &[&at(9, 0)]), Some(2));
}

/// Namesakes on one line: lcov cannot tell them apart, whatever their
/// symbols spell (`<B as T<u8>>::q`, `m::q`, two instances of one generic),
/// so neither gets a run; a JSON export places each by its column, a run
/// that never happened included (#89 R7).
#[test]
fn namesakes_on_one_line_are_told_apart_by_their_column_only() {
    let (a, b) = (at(2, 0), at(2, 30));
    let lcov = report(&[
        ("probe::B::q", Some(2), None, 0),
        ("probe::q", Some(2), None, 5),
    ]);
    assert_eq!(lcov.of_function("q", &a, &[&b]), None);
    assert_eq!(lcov.of_function("q", &b, &[&a]), None);
    let json = report(&[
        ("<probe::B as probe::T<u8>>::q", Some(2), Some(1), 3),
        ("<probe::B as probe::T<u16>>::q", Some(2), Some(31), 0),
        ("<probe::B as probe::T<u16>>::q", Some(2), Some(23), 4),
    ]);
    assert_eq!(json.of_function("q", &a, &[&b]), Some(3));
    assert_eq!(json.of_function("q", &b, &[&a]), Some(0));
    // On lines of their own, lcov tells them apart too.
    let apart = report(&[
        ("probe::q", Some(2), None, 1),
        ("probe::q", Some(5), None, 0),
    ]);
    assert_eq!(apart.of_function("q", &at(2, 0), &[&at(5, 0)]), Some(1));
    assert_eq!(apart.of_function("q", &at(5, 0), &[&at(2, 0)]), Some(0));
}

/// Every instance of a generic function starts where it does: they add up.
#[test]
fn the_instances_of_a_generic_function_add_up() {
    let json = report(&[
        ("_RINvCsYOqzBR60ui_5probe3genhEB2_", Some(4), Some(5), 2),
        ("_RINvCsYOqzBR60ui_5probe3gentEB2_", Some(4), Some(5), 0),
    ]);
    assert_eq!(json.of_function("gen", &at(4, 4), &[]), Some(2));
}

/// A JSON run is a function's where it starts between its header and its
/// body's `{`, whatever its symbol: `#[async_trait]` and attribute macros
/// that wrap the body leave one at the `{` alone, `#[export_name]` renames
/// it, and a function a macro writes on the header's line is no part of it
/// (#89 R8-03, R8-06).
#[test]
fn a_json_run_is_placed_by_where_it_starts_alone() {
    let me = Declared {
        start: (3, 60),
        body: (4, 0),
    };
    let runs = report(&[
        ("probe::m::q", Some(3), Some(33), 0),
        ("<probe::A as probe::T>::q", Some(4), Some(1), 1),
    ]);
    assert_eq!(runs.of_function("q", &me, &[]), Some(1));
    let exported = report(&[
        ("other_export", Some(1), Some(30), 1),
        ("q", Some(1), Some(66), 0),
    ]);
    let q = Declared {
        start: (1, 29),
        body: (1, 44),
    };
    let z = Declared {
        start: (1, 65),
        body: (1, 80),
    };
    assert_eq!(exported.of_function("q", &q, &[]), Some(1));
    assert_eq!(exported.of_function("z", &z, &[]), Some(0));
    // A closure in the body starts behind the `{`: no run of the function.
    let closure = report(&[("probe::q::{closure#0}", Some(3), Some(70), 0)]);
    let one_line = Declared {
        start: (3, 0),
        body: (3, 12),
    };
    assert_eq!(closure.of_function("q", &one_line, &[]), None);
}

/// A raw name and its plain spelling are one name to rustc: two functions
/// so named on one line are namesakes for lcov (#89 R8-04).
#[test]
fn a_raw_name_and_its_plain_spelling_are_namesakes() {
    let runs = report(&[("probe::q", Some(1), None, 0)]);
    assert_eq!(runs.of_function("r#q", &at(1, 17), &[&at(1, 45)]), None);
    assert_eq!(runs.of_function("q", &at(1, 45), &[&at(1, 17)]), None);
}
