//! Which runs of a report are a function's: a run at its line whose owner
//! fits it, or that no namesake on that line can claim.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::executions::Executions;
use crate::adapters::analyzers::tq::lcov::LcovFileData;

/// A report of `(symbol, line, hits)`.
fn report(runs: &[(&str, usize, u64)]) -> Executions {
    let hits = runs.iter().map(|(s, _, h)| (s.to_string(), *h)).collect();
    let lines = runs.iter().map(|(s, l, _)| (s.to_string(), *l)).collect();
    Executions::of(&LcovFileData {
        function_hits: hits,
        line_hits: HashMap::new(),
        function_lines: lines,
    })
}

#[test]
fn a_free_function_of_a_crate_named_in_capitals_has_its_runs() {
    let runs = report(&[("_RNvCsaWf28xSKj6K_4Cov46render", 1, 1)]);
    assert_eq!(runs.of_function("render", 1, None, &[]), Some(1));
    let in_module = report(&[("probe::Tools::render", 1, 2)]);
    assert_eq!(in_module.of_function("render", 1, None, &[]), Some(2));
}

#[test]
fn a_method_whose_symbol_names_another_owner_has_its_runs_without_a_rival() {
    // A trait's default method is recorded for the implementing type, or for
    // `_`; a method of `impl Tr for &B` for `B`.
    let default = report(&[
        ("<_ as probe::Tr>::never", 3, 0),
        ("<probe::B as probe::Tr>::never", 3, 2),
    ]);
    assert_eq!(default.of_function("never", 3, Some("Tr"), &[]), Some(2));
    let by_ref = report(&[("<&probe::B as probe::Tr>::base", 7, 4)]);
    assert_eq!(by_ref.of_function("base", 7, Some(""), &[]), Some(4));
}

#[test]
fn namesakes_on_one_line_each_keep_their_own_runs() {
    let runs = report(&[("probe::B::q", 2, 0), ("probe::q", 2, 5)]);
    assert_eq!(runs.of_function("q", 2, None, &[(2, Some("B"))]), Some(5));
    assert_eq!(runs.of_function("q", 2, Some("B"), &[(2, None)]), Some(0));
    // A run another line records says nothing.
    assert_eq!(runs.of_function("q", 9, None, &[]), None);
}
