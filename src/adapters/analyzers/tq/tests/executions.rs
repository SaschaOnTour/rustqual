//! Which runs of a report are a function's: a run within its header whose
//! symbol names the function's path, and no namesake's path closer.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::executions::{Declared, Executions};
use crate::adapters::analyzers::tq::lcov::LcovFileData;

/// A report of `(symbol, line, hits)`.
fn report(runs: &[(&str, usize, u64)]) -> Executions {
    let functions = runs
        .iter()
        .map(|(s, l, h)| ((s.to_string(), Some(*l)), *h))
        .collect();
    Executions::of(&LcovFileData {
        functions,
        line_hits: HashMap::new(),
    })
}

/// A function whose name stands on `line`, its header there too, with the
/// names rustc writes in front of its own.
fn at(line: usize, path: &[&str]) -> Declared {
    Declared {
        lines: (line, line),
        path: path.iter().map(|s| s.to_string()).collect(),
        arguments: Vec::new(),
    }
}

#[test]
fn a_free_function_of_a_crate_named_in_capitals_has_its_runs() {
    let runs = report(&[("_RNvCsaWf28xSKj6K_4Cov46render", 1, 1)]);
    assert_eq!(runs.of_function("render", &at(1, &[]), &[]), Some(1));
    let in_module = report(&[("probe::Tools::render", 1, 2)]);
    assert_eq!(in_module.of_function("render", &at(1, &[]), &[]), Some(2));
}

#[test]
fn a_method_whose_symbol_names_another_owner_has_its_runs() {
    // A trait's default method is recorded for the implementing type, or for
    // `_`; a method of `impl Tr for &B` for `B`.
    let default = report(&[
        ("<_ as probe::Tr>::never", 3, 0),
        ("<probe::B as probe::Tr>::never", 3, 2),
    ]);
    assert_eq!(default.of_function("never", &at(3, &["Tr"]), &[]), Some(2));
    let by_ref = report(&[("<&probe::B as probe::Tr>::base", 7, 4)]);
    let method = at(7, &["B", "Tr"]);
    assert_eq!(by_ref.of_function("base", &method, &[]), Some(4));
}

#[test]
fn namesakes_on_one_line_each_keep_their_own_runs() {
    let runs = report(&[("probe::B::q", 2, 0), ("probe::q", 2, 5)]);
    let (free, method) = (at(2, &[]), at(2, &["B"]));
    assert_eq!(runs.of_function("q", &free, &[&method]), Some(5));
    assert_eq!(runs.of_function("q", &method, &[&free]), Some(0));
    // A run another line records says nothing.
    assert_eq!(runs.of_function("q", &at(9, &[]), &[]), None);
}

/// What tells two namesakes on one line apart is any name the symbol has in
/// front of theirs: a module, an outer function, a trait, the arguments of an
/// `impl`, the trait of `impl dyn T` (#89 R3-06, R3-07).
#[test]
fn namesakes_on_one_line_are_told_apart_by_their_paths() {
    let modules = report(&[("probe::m::q", 1, 1), ("probe::n::q", 1, 0)]);
    let (m, n) = (at(1, &["m"]), at(1, &["n"]));
    assert_eq!(modules.of_function("q", &m, &[&n]), Some(1));
    assert_eq!(modules.of_function("q", &n, &[&m]), Some(0));

    let locals = report(&[("probe::one::leaf", 1, 1), ("probe::two::leaf", 1, 0)]);
    let (one, two) = (at(1, &["one"]), at(1, &["two"]));
    assert_eq!(locals.of_function("leaf", &two, &[&one]), Some(0));

    let traits = report(&[
        ("<probe::B as probe::T>::q", 2, 1),
        ("<probe::B as probe::U>::q", 2, 0),
    ]);
    let (t, u) = (at(2, &["B", "T"]), at(2, &["B", "U"]));
    assert_eq!(traits.of_function("q", &t, &[&u]), Some(1));
    assert_eq!(traits.of_function("q", &u, &[&t]), Some(0));

    let generic = report(&[("<probe::B<u8>>::q", 2, 1), ("<probe::B<u16>>::q", 2, 0)]);
    let typed = |argument: &str| Declared {
        arguments: vec![argument.to_string()],
        ..at(2, &["B"])
    };
    let (small, wide) = (typed("u8"), typed("u16"));
    assert_eq!(generic.of_function("q", &small, &[&wide]), Some(1));
    assert_eq!(generic.of_function("q", &wide, &[&small]), Some(0));

    let dyn_method = report(&[("<dyn probe::T>::q", 2, 0), ("probe::q", 2, 1)]);
    let (method, free) = (at(2, &["T"]), at(2, &[]));
    assert_eq!(dyn_method.of_function("q", &method, &[&free]), Some(0));
    assert_eq!(dyn_method.of_function("q", &free, &[&method]), Some(1));
}

/// rustc records the line a header starts on, `pub fn` included; the name
/// can stand below it (#89 R3-08).
#[test]
fn a_run_counts_anywhere_in_the_header() {
    let runs = report(&[("probe::q", 1, 0)]);
    let split = Declared {
        lines: (1, 2),
        ..at(2, &[])
    };
    assert_eq!(runs.of_function("q", &split, &[]), Some(0));
}

/// A raw identifier is written without its `r#` in a symbol (#89 R3-09).
#[test]
fn a_raw_identifier_has_its_runs() {
    let runs = report(&[("probe::match", 1, 0)]);
    assert_eq!(runs.of_function("r#match", &at(1, &[]), &[]), Some(0));
}

/// Two reports merged, one with the `FN` line of a symbol and one without:
/// the runs without a line are that function's too.
#[test]
fn runs_of_a_symbol_without_a_line_add_to_those_with_one() {
    let functions = [
        (("probe::q".to_string(), Some(1)), 2),
        (("probe::q".to_string(), None), 3),
        (("probe::other".to_string(), None), 7),
    ];
    let runs = Executions::of(&LcovFileData {
        functions: functions.into_iter().collect(),
        line_hits: HashMap::new(),
    });
    assert_eq!(runs.of_function("q", &at(1, &[]), &[]), Some(5));
}
