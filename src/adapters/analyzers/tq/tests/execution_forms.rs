//! Runs of namesakes that only a value or a trait's arguments tell apart,
//! and a report that has fewer runs than declarations (#89 R6-02, R6-10,
//! R6-11). The symbols are those `cargo llvm-cov` wrote for the probes.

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

/// A function on `line` with the names rustc writes in front of its own,
/// the arguments of its `impl`'s type and of its trait.
fn declared(line: usize, path: &[&str], arguments: &[&str], of_trait: &[&str]) -> Declared {
    let owned = |names: &[&str]| names.iter().map(|s| s.to_string()).collect();
    Declared {
        lines: (line, line),
        path: owned(path),
        arguments: owned(arguments),
        trait_arguments: owned(of_trait),
    }
}

/// The runs of `q` for `a` beside `b`, and for `b` beside `a`.
fn each_own(runs: &Executions, a: &Declared, b: &Declared) -> (Option<u64>, Option<u64>) {
    (
        runs.of_function("q", a, &[b]),
        runs.of_function("q", b, &[a]),
    )
}

/// `impl B<'a'>` and `impl B<'b'>` on one line: a `char` argument is a
/// value, not a lifetime to leave out (R6-10). `impl T<u8> for B` and
/// `impl T<u16> for B` on one line: the trait's arguments tell them apart
/// (R6-11).
#[test]
fn a_char_or_a_trait_argument_tells_two_impls_apart() {
    let char_runs = report(&[
        ("_RNvMCs1kzHENqIFqo_10probe_charINtB2_1BKc61_E1q", 2, 1),
        ("_RNvMs_Cs1kzHENqIFqo_10probe_charINtB4_1BKc62_E1q", 2, 0),
    ]);
    let trait_runs = report(&[
        (
            "_RNvXCs5kkBy80SqlW_14probe_traitgenNtB2_1BINtB2_1ThE1q",
            2,
            1,
        ),
        (
            "_RNvXs_Cs5kkBy80SqlW_14probe_traitgenNtB4_1BINtB4_1TtE1q",
            2,
            0,
        ),
    ]);
    let cases = [
        (
            char_runs,
            declared(2, &["B"], &["'a'"], &[]),
            declared(2, &["B"], &["'b'"], &[]),
        ),
        (
            trait_runs,
            declared(2, &["B", "T"], &[], &["u8"]),
            declared(2, &["B", "T"], &[], &["u16"]),
        ),
    ];
    for (runs, a, b) in cases {
        assert_eq!(each_own(&runs, &a, &b), (Some(1), Some(0)), "{a:?}");
    }
}

/// Two local `q` of one body on one line and a single run that never ran:
/// one of the two may be no part of the build (`#[cfg(not(test))]`), so
/// the run says nothing of either (R6-02). With a run each, both never ran.
#[test]
fn fewer_runs_than_namesakes_say_nothing() {
    let a = declared(1, &["run"], &[], &[]);
    let b = declared(1, &["run"], &[], &[]);
    let one = report(&[("_RNvNvCseBpDNFITt5z_9probe_cfg3run1q", 1, 0)]);
    assert_eq!(each_own(&one, &a, &b), (None, None));
    let two = report(&[
        ("_RNvNvCs4q5wbpfGIrs_5probe3run1q", 1, 0),
        ("_RNvNvCs4q5wbpfGIrs_5probe3runs_1q", 1, 0),
    ]);
    assert_eq!(each_own(&two, &a, &b), (Some(0), Some(0)));
    // A namesake the runs fit less closely needs no run of its own.
    let other = declared(1, &[], &[], &[]);
    assert_eq!(two.of_function("q", &a, &[&b, &other]), Some(0));
}
