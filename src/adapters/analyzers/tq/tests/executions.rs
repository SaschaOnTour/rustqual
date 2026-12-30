//! Which runs of a report are a function's: one that starts where its header
//! does (a JSON export), or one in its header and in no namesake's (lcov,
//! which gives a line only). What a symbol spells is never read back.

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

/// A function whose header starts at `line`, 0-based `column`, its name on
/// that line too.
fn at(line: usize, column: usize) -> Declared {
    Declared {
        lines: (line, line),
        column,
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
        lines: (1, 2),
        column: 0,
    };
    assert_eq!(runs.of_function("q", &split, &[]), Some(0));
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
        ("<probe::B as probe::T<u16>>::q", Some(2), Some(9), 4),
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

/// `#[async_trait]` and attribute macros that wrap the body leave no run at
/// the header, only one at the body's `{`: in the header, it is the
/// function's, as an lcov run there would be, and not where a namesake's
/// header holds that line too.
#[test]
fn a_run_inside_the_header_counts_where_none_starts_at_it() {
    let wrapped = report(&[("<probe::Imp as probe::Serve>::serve", Some(8), Some(40), 0)]);
    assert_eq!(wrapped.of_function("serve", &at(8, 4), &[]), Some(0));
    let rival = at(8, 50);
    assert_eq!(wrapped.of_function("serve", &at(8, 4), &[&rival]), None);
    // Where a run starts at the header, the others on its line are not its.
    let exact = report(&[
        ("probe::q", Some(3), Some(1), 2),
        ("probe::q::{closure#0}", Some(3), Some(20), 0),
    ]);
    assert_eq!(exact.of_function("q", &at(3, 0), &[]), Some(2));
    // A run below the header is not the function's.
    let below = report(&[("probe::q", Some(4), Some(5), 0)]);
    assert_eq!(below.of_function("q", &at(3, 0), &[]), None);
}
