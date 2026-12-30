//! Which runs of a report are a function's: one that starts between the
//! first word of its header and its body's `{` (a JSON export, whatever its
//! symbol), or one of its key on those lines and on no namesake's (lcov,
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

/// A function of key `key` whose header starts at `line`, 0-based `column`,
/// its body's `{` 20 characters on.
fn at(key: &str, line: usize, column: usize) -> Declared {
    spanning(key, (line, column), (line, column + 20))
}

/// A function of key `key` from `start` to its `{` at `body`.
fn spanning(key: &str, start: (usize, usize), body: (usize, usize)) -> Declared {
    Declared {
        key: Some(key.to_string()),
        start,
        body,
    }
}

#[test]
fn a_run_of_its_name_in_its_header_is_its_own() {
    let runs = report(&[("_RNvCsaWf28xSKj6K_4Cov46render", Some(1), None, 1)]);
    assert_eq!(runs.runs_of(&[at("render", 1, 0)]), [Some(1)]);
    // A trait's default method is recorded for each implementing type.
    let default = report(&[
        ("<_ as probe::Tr>::never", Some(3), None, 0),
        ("<probe::B as probe::Tr>::never", Some(3), None, 2),
    ]);
    assert_eq!(default.runs_of(&[at("never", 3, 4)]), [Some(2)]);
    // A run another line records says nothing.
    let other_line = report(&[("probe::q", Some(2), None, 5)]);
    assert_eq!(other_line.runs_of(&[at("q", 9, 0)]), [None]);
}

/// rustc records the line a header starts on, `pub fn` included; the name
/// can stand below it (#89 R3-08).
#[test]
fn a_run_counts_anywhere_in_the_header() {
    let runs = report(&[("probe::q", Some(1), None, 0)]);
    let split = spanning("q", (1, 0), (3, 0));
    assert_eq!(runs.runs_of(std::slice::from_ref(&split)), [Some(0)]);
    // `#[async_trait]` records a method at its `{`, also on a line of its own.
    let wrapped = report(&[("probe::q", Some(3), None, 1)]);
    assert_eq!(wrapped.runs_of(&[split]), [Some(1)]);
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
    assert_eq!(runs.runs_of(&[at("q", 1, 0)]), [Some(5)]);
    assert_eq!(
        runs.runs_of(&[at("q", 1, 0), at("q", 9, 0)]),
        [Some(2), None]
    );
}

/// Namesakes on one line: lcov cannot tell them apart, whatever their
/// symbols spell (`<B as T<u8>>::q`, `m::q`, two instances of one generic),
/// so neither gets a run; a JSON export places each by its column, a run
/// that never happened included (#89 R7).
#[test]
fn namesakes_on_one_line_are_told_apart_by_their_column_only() {
    let both = [at("q", 2, 0), at("q", 2, 30)];
    let lcov = report(&[
        ("probe::B::q", Some(2), None, 0),
        ("probe::q", Some(2), None, 5),
    ]);
    assert_eq!(lcov.runs_of(&both), [None, None]);
    let json = report(&[
        ("<probe::B as probe::T<u8>>::q", Some(2), Some(1), 3),
        ("<probe::B as probe::T<u16>>::q", Some(2), Some(31), 0),
        ("<probe::B as probe::T<u16>>::q", Some(2), Some(23), 4),
    ]);
    assert_eq!(json.runs_of(&both), [Some(3), Some(0)]);
    // On lines of their own, lcov tells them apart too.
    let apart = report(&[
        ("probe::q", Some(2), None, 1),
        ("probe::q", Some(5), None, 0),
    ]);
    assert_eq!(
        apart.runs_of(&[at("q", 2, 0), at("q", 5, 0)]),
        [Some(1), Some(0)]
    );
}

/// Every instance of a generic function starts where it does: they add up.
#[test]
fn the_instances_of_a_generic_function_add_up() {
    let json = report(&[
        ("_RINvCsYOqzBR60ui_5probe3genhEB2_", Some(4), Some(5), 2),
        ("_RINvCsYOqzBR60ui_5probe3gentEB2_", Some(4), Some(5), 3),
    ]);
    assert_eq!(json.runs_of(&[at("gen", 4, 4)]), [Some(5)]);
}

/// A JSON run is a function's where it starts between its header and its
/// body's `{`, whatever its symbol: `#[async_trait]` and attribute macros
/// that wrap the body leave one at the `{` alone, `#[export_name]` renames
/// it, and a function a macro writes on the header's line is no part of it
/// (#89 R8-03, R8-06).
#[test]
fn a_json_run_is_placed_by_where_it_starts_alone() {
    let runs = report(&[
        ("probe::m::q", Some(3), Some(33), 0),
        ("<probe::A as probe::T>::q", Some(4), Some(1), 1),
    ]);
    let wrapped = spanning("q", (3, 60), (4, 0));
    assert_eq!(runs.runs_of(&[wrapped]), [Some(1)]);
    let exported = report(&[
        ("other_export", Some(1), Some(30), 1),
        ("q", Some(1), Some(66), 0),
    ]);
    let q = spanning("q", (1, 29), (1, 44));
    let z = spanning("z", (1, 65), (1, 80));
    assert_eq!(exported.runs_of(&[q, z]), [Some(1), Some(0)]);
    // A closure in the body starts behind the `{`: no run of the function.
    let closure = report(&[("probe::q::{closure#0}", Some(3), Some(70), 0)]);
    let one_line = spanning("q", (3, 0), (3, 12));
    assert_eq!(closure.runs_of(&[one_line]), [None]);
}

/// An `impl` in the `const` block of a signature puts a function inside the
/// span of another: its run is its own, not the outer one's too (#89 R9-07).
#[test]
fn a_json_run_goes_to_the_innermost_span_alone() {
    let runs = report(&[
        ("probe::q", Some(2), Some(1), 0),
        ("<probe::S>::z", Some(2), Some(23), 1),
    ]);
    let nested = [
        spanning("q", (2, 0), (2, 50)),
        spanning("z", (2, 22), (2, 36)),
    ];
    assert_eq!(runs.runs_of(&nested), [Some(0), Some(1)]);
}

/// The functions of a file come in no order of place (those declared in
/// bodies come last): each run still finds its own span.
#[test]
fn spans_given_out_of_order_place_each_run() {
    let runs = report(&[
        ("probe::outer", Some(1), Some(1), 1),
        ("probe::later", Some(5), Some(1), 2),
        ("probe::outer::inner", Some(2), Some(5), 3),
    ]);
    let functions = [at("outer", 1, 0), at("later", 5, 0), at("inner", 2, 4)];
    assert_eq!(runs.runs_of(&functions), [Some(1), Some(2), Some(3)]);
}

/// A run behind a nested span but inside the outer one is the outer
/// function's: the walk back goes past the nested span (`reach` is the
/// farthest `{` so far, not the last one).
#[test]
fn a_run_behind_a_nested_span_is_the_outer_ones() {
    let runs = report(&[("probe::q", Some(3), Some(1), 4)]);
    let functions = [
        spanning("q", (1, 0), (3, 0)),
        spanning("z", (2, 4), (2, 20)),
    ];
    assert_eq!(runs.runs_of(&functions), [Some(4), None]);
}

/// A raw name and its plain spelling are one name to rustc: two functions
/// so named on one line are namesakes for lcov (#89 R8-04).
#[test]
fn a_raw_name_and_its_plain_spelling_are_namesakes() {
    let runs = report(&[("probe::q", Some(1), None, 0)]);
    let both = [at("q", 1, 17), at("q", 1, 45)];
    assert_eq!(runs.runs_of(&both), [None, None]);
}

/// A function `#[export_name]` names has no key: no lcov run is its, not
/// even one of a Rust function of its name a macro writes on its line
/// (#89 R9 differential).
#[test]
fn an_exported_function_takes_no_lcov_run() {
    let runs = report(&[("probe::m::q", Some(1), None, 0), ("q", Some(1), None, 1)]);
    let exported = Declared {
        key: None,
        ..at("q", 1, 0)
    };
    assert_eq!(runs.runs_of(&[exported]), [None]);
}

/// A linker symbol (what `#[no_mangle]` and `#[export_name]` write) answers
/// only a `#[no_mangle]` function of exactly that name: an `#[export_name]`
/// may spell another function's name or `r#q`, so a Rust function never
/// takes one (#89 R9-01, R9-02, R9-10).
#[test]
fn a_linker_symbol_answers_only_a_function_without_mangling() {
    let runs = report(&[
        ("r#q", Some(1), None, 1),
        ("q", Some(1), None, 0),
        ("probe::q", Some(1), None, 3),
        ("open", Some(5), None, 2),
    ]);
    let functions = [at("q", 1, 40), at("@open", 5, 0), at("open", 5, 30)];
    assert_eq!(runs.runs_of(&functions), [Some(3), Some(2), None]);
}
