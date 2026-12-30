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
        trait_arguments: Vec::new(),
    }
}

/// The runs of `name` for `a` beside `b`, and for `b` beside `a`.
fn each_own(
    runs: &Executions,
    name: &str,
    a: &Declared,
    b: &Declared,
) -> (Option<u64>, Option<u64>) {
    (
        runs.of_function(name, a, &[b]),
        runs.of_function(name, b, &[a]),
    )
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

/// Runs of `q` in a report, the paths of two namesakes `q` on the line of
/// the first run with the arguments of their `impl`s, and the runs each
/// keeps.
type Pair = (
    &'static [(&'static str, usize, u64)],
    (&'static [&'static str], &'static [&'static str]),
    (&'static [&'static str], &'static [&'static str]),
    (Option<u64>, Option<u64>),
);

/// What tells two namesakes on one line apart is any name the symbol has in
/// front of theirs: a type, a module, an outer function, a trait, the trait
/// of `impl dyn T` (#89 R3-06, R3-07); the arguments of an `impl` in their
/// places (`B<u8, u16>` is not `B<u16, u8>`, R4-05). Two a symbol cannot
/// tell apart, two local `q` of one body, get no runs: a run of the one
/// would count for both (R4-06).
const PAIRS: &[Pair] = &[
    (
        &[("probe::B::q", 2, 0), ("probe::q", 2, 5)],
        (&[], &[]),
        (&["B"], &[]),
        (Some(5), Some(0)),
    ),
    (
        &[("probe::m::q", 1, 1), ("probe::n::q", 1, 0)],
        (&["m"], &[]),
        (&["n"], &[]),
        (Some(1), Some(0)),
    ),
    (
        &[("probe::one::q", 1, 1), ("probe::two::q", 1, 0)],
        (&["one"], &[]),
        (&["two"], &[]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B as probe::T>::q", 2, 1),
            ("<probe::B as probe::U>::q", 2, 0),
        ],
        (&["B", "T"], &[]),
        (&["B", "U"], &[]),
        (Some(1), Some(0)),
    ),
    (
        &[("<dyn probe::T>::q", 2, 0), ("probe::q", 2, 1)],
        (&["T"], &[]),
        (&[], &[]),
        (Some(0), Some(1)),
    ),
    (
        &[("<probe::B<u8>>::q", 2, 1), ("<probe::B<u16>>::q", 2, 0)],
        (&["B"], &["u8"]),
        (&["B"], &["u16"]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B<u8, u16>>::q", 2, 1),
            ("<probe::B<u16, u8>>::q", 2, 0),
        ],
        (&["B"], &["u8", "u16"]),
        (&["B"], &["u16", "u8"]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B<u8, u16>>::q", 2, 1),
            ("<probe::B<u8, u8>>::q", 2, 0),
        ],
        (&["B"], &["u8", "u8"]),
        (&["B"], &["u8", "u16"]),
        (Some(0), Some(1)),
    ),
    (
        &[
            ("_RNvNvCs4q5wbpfGIrs_5probe3run1q", 2, 1),
            ("_RNvNvCs4q5wbpfGIrs_5probe3runs_1q", 2, 0),
        ],
        (&["run"], &[]),
        (&["run"], &[]),
        (None, None),
    ),
    // Two a symbol cannot tell apart that both never ran: neither did.
    (
        &[
            ("_RNvNvCs4q5wbpfGIrs_5probe3run1q", 2, 0),
            ("_RNvNvCs4q5wbpfGIrs_5probe3runs_1q", 2, 0),
        ],
        (&["run"], &[]),
        (&["run"], &[]),
        (Some(0), Some(0)),
    ),
    // Arguments are compared whole, not by their last name (R5-03).
    (
        &[
            ("<probe::B<alloc::vec::Vec<u8>>>::q", 2, 1),
            ("<probe::B<alloc::vec::Vec<u16>>>::q", 2, 0),
        ],
        (&["B"], &["Vec < u8 >"]),
        (&["B"], &["Vec < u16 >"]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B<probe::m::C>>::q", 2, 1),
            ("<probe::B<probe::n::C>>::q", 2, 0),
        ],
        (&["B"], &["m :: C"]),
        (&["B"], &["n :: C"]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B<*const u8>>::q", 2, 1),
            ("<probe::B<*mut u8>>::q", 2, 0),
        ],
        (&["B"], &["* const u8"]),
        (&["B"], &["* mut u8"]),
        (Some(1), Some(0)),
    ),
    (
        &[
            ("<probe::B<[u8; 2]>>::q", 2, 1),
            ("<probe::B<[u8; 3]>>::q", 2, 0),
        ],
        (&["B"], &["[u8 ; 2]"]),
        (&["B"], &["[u8 ; 3]"]),
        (Some(1), Some(0)),
    ),
    (
        &[("<probe::B<&u8>>::q", 2, 1), ("<probe::B<&u16>>::q", 2, 0)],
        (&["B"], &["& 'static u8"]),
        (&["B"], &["& 'static u16"]),
        (Some(1), Some(0)),
    ),
    // A name outside ASCII is no place to cut a text (R5-01).
    (
        &[
            ("<probe::B<probe::Ä>>::q", 2, 1),
            ("<probe::B<probe::Boo>>::q", 2, 0),
        ],
        (&["B"], &["Ä"]),
        (&["B"], &["Boo"]),
        (Some(1), Some(0)),
    ),
    (
        &[("<probe::Größe>::q", 2, 1), ("probe::q", 2, 0)],
        (&["Größe"], &[]),
        (&[], &[]),
        (Some(1), Some(0)),
    ),
    // `crate::` names where a path starts, not a module the symbol has.
    (
        &[
            ("<probe::B<probe::m::C>>::q", 2, 1),
            ("<probe::B<probe::n::C>>::q", 2, 0),
        ],
        (&["B"], &["crate::m::C"]),
        (&["B"], &["self::n::C"]),
        (Some(1), Some(0)),
    ),
    // A run a namesake fits better is that one's, though it never ran: it
    // says nothing about the other, which has no run of its own.
    (
        &[("<probe::B<u16>>::q", 2, 0)],
        (&["B"], &["u8"]),
        (&["B"], &["u16"]),
        (None, Some(0)),
    ),
    (
        &[("<probe::B>::q", 2, 0)],
        (&[], &[]),
        (&["B"], &[]),
        (None, Some(0)),
    ),
];

#[test]
fn namesakes_on_one_line_each_keep_their_own_runs() {
    let declared = |line: usize, (path, arguments): (&[&str], &[&str])| Declared {
        arguments: arguments.iter().map(|a| a.to_string()).collect(),
        ..at(line, path)
    };
    for (runs, a, b, expected) in PAIRS {
        let line = runs[0].1;
        let (a, b) = (declared(line, *a), declared(line, *b));
        assert_eq!(each_own(&report(runs), "q", &a, &b), *expected, "{runs:?}");
    }
    // A run another line records says nothing.
    let runs = report(&[("probe::q", 2, 5)]);
    assert_eq!(runs.of_function("q", &at(9, &[]), &[]), None);
}
