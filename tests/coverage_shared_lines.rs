//! A run of another function on the same line is no measurement of a
//! function (#89 R8, R10): an `llvm-cov` JSON export's runs are placed by
//! where they start, whatever their symbols say, and what the report holds
//! no run of is not judged.

mod coverage_evaluation;
mod coverage_support;
mod json_export;

use coverage_support::{column_of, json_report, pairs, tq_findings};
use json_export::{export, with_segments};

/// Compiled out of the test build, as `r#q` beside its test twin `q`.
const RAW: &str = "#[cfg(not(test))]fn r#q()->u8{1} #[cfg(test)]fn q()->u8{2}\n\
                   #[test]fn check(){assert_eq!(other(),1);}\npub fn other()->u8{1}\n";
/// `RAW` the other way round: the test build has `r#q`, whose run is `q`'s
/// name.
const RAW_IN_TESTS: &str = "#[cfg(test)]fn r#q()->u8{2} #[cfg(not(test))]fn q()->u8{1}\n\
                            #[test]fn check(){assert_eq!(other(),1);}\npub fn other()->u8{1}\n";
/// Each named by the other's symbol.
const EXPORTED: &str =
    "#[export_name=\"other_export\"]pub fn q()->u8{1} #[export_name=\"q\"]pub fn z()->u8{2}\n\
                        #[test]fn check(){assert_eq!(q(),1);}\n";
/// Logic of a function compiled out of the test build, on `m::z`'s line.
const LOGIC: &str =
    "#[cfg(not(test))]pub fn q(x:bool)->u8{if x{1}else{0}} pub mod m{pub fn z()->u8{2}}\n\
                     #[test]fn check(){assert_eq!(other(),1);}\npub fn other()->u8{1}\n";
/// A method whose `{` stands below a function a macro writes on its line.
const WRAPPED: &str = "pub trait T{fn q(&self)->u8;}\npub struct A;\n\
                       macro_rules! mk{()=>{pub fn q()->u8{0}}} pub mod m{mk!();} impl T for A{fn q(&self)->u8\n\
                       {1}}\n#[test]fn check(){assert_eq!(A.q(),1);}\n";

/// A free function and a trait default whose `{` stands below the header.
const FREE_BELOW: &str = "pub fn q()->u8\n{1}\n#[test]fn check(){assert_eq!(q(),1);}\n";
const DEFAULT_BELOW: &str = "pub trait T{fn q(&self)->u8\n{1}}\n\
                             pub struct A;impl T for A{}\n#[test]fn check(){assert_eq!(A.q(),1);}\n";
/// An exported `q` beside a `q` a macro writes on its line, which never
/// runs; the export name may stand behind a `cfg_attr`.
const EXPORTED_BESIDE_A_MACRO: &str =
    "#[export_name=\"other_export\"]pub fn q()->u8{1} macro_rules! gen{()=>{pub mod m{pub fn q()->u8{2}}}} gen!();\n\
     #[test]fn check(){assert_eq!(q(),1);}\n";
const EXPORTED_BEHIND_CFG_ATTR: &str =
    "#[cfg_attr(test, export_name=\"other_export\")]pub fn q()->u8{1} macro_rules! gen{()=>{pub mod m{pub fn q()->u8{2}}}} gen!();\n\
     #[test]fn check(){assert_eq!(q(),1);}\n";
/// A method `#[no_mangle]` names `q`, beside a free `q` on its line.
const UNMANGLED_METHOD: &str =
    "pub struct S;impl S{#[no_mangle]pub fn q()->u8{1}} pub fn r#q()->u8{2}\n\
     #[test]fn check(){assert_eq!(r#q(),2);}\n";
/// `#[unsafe(no_mangle)]` (Rust 2024) beside a function that ran.
const UNMANGLED: &str = "#[unsafe(no_mangle)]pub fn q()->u8{1} pub fn z()->u8{2}\n\
                         #[test]fn check(){assert_eq!(z(),2);}\n";
/// Two alternatives for one linker name, one per build (#89 R10-04).
const STUB_IN_TESTS: &str =
    "#[cfg(not(test))]#[unsafe(no_mangle)]pub extern \"C\" fn hook()->u8{1} #[cfg(test)]#[unsafe(export_name=\"hook\")]pub extern \"C\" fn stub()->u8{2}\n\
     #[test]fn check(){assert_eq!(other(),1);}\npub fn other()->u8{1}\n";
/// A `no_mangle` only outside the tests, and a test stand-in exporting its
/// name that never runs (#89 R10-02).
const SWAPPED_IN_TESTS: &str =
    "#[cfg_attr(not(test), no_mangle)]pub fn q()->u8{1} #[cfg(test)]#[unsafe(export_name=\"q\")]pub fn alt()->u8{2}\n\
     #[test]fn check(){assert_eq!(q(),1);}\n";

/// A case: its name, the source, the report and the findings expected.
type Case = (
    &'static str,
    &'static str,
    String,
    &'static [(&'static str, &'static str)],
);

/// Operation: one comparison per case.
fn check(cases: Vec<Case>) {
    for (case, lib, report, expected) in cases {
        assert_eq!(tq_findings(lib, &report), pairs(expected), "{case}");
    }
}

/// A run of another function on the same line is no measurement of a
/// function compiled out of the test build (`cfg(not(test))`, also as `r#q`
/// beside `q`), whatever the two are named or export (#89 R8-04, R8-12,
/// R10-02, R10-04). Positions as a real export gives them.
#[test]
fn a_run_on_the_line_is_no_measurement_of_a_function_compiled_out() {
    let other = ("probe::other", 3, 1, 1);
    let at = |lib: &str, needle: &str, nth: usize| column_of(lib, 1, needle, nth);
    let raw = [("probe::q", 1, at(RAW, "fn q", 0), 0), other];
    let raw_in_tests = [("probe::r#q", 1, at(RAW_IN_TESTS, "fn r#q", 0), 0), other];
    let logic = [("probe::m::z", 1, 65, 0), other];
    let stub = [("hook", 1, at(STUB_IN_TESTS, "pub extern", 1), 0), other];
    let swapped = [
        ("probe::q", 1, at(SWAPPED_IN_TESTS, "pub fn q", 0), 1),
        ("q", 1, at(SWAPPED_IN_TESTS, "pub fn alt", 0), 0),
    ];
    let lines = [(1, 0), (3, 1)];
    check(vec![
        ("raw", RAW, json_report(&raw, &lines), &[]),
        (
            "raw_in_tests",
            RAW_IN_TESTS,
            json_report(&raw_in_tests, &lines),
            &[],
        ),
        (
            "logic",
            LOGIC,
            json_report(&logic, &lines),
            &[("uncovered", "m::z")],
        ),
        (
            "stub_in_tests",
            STUB_IN_TESTS,
            json_report(&stub, &lines),
            &[],
        ),
        (
            "swapped_in_tests",
            SWAPPED_IN_TESTS,
            json_report(&swapped, &[(1, 1)]),
            &[],
        ),
    ]);
}

/// A run of another function on the same line is no measurement of a
/// function `#[export_name]` renames, also behind a `cfg_attr`, nor of one
/// whose `{` stands below a function a macro writes on its header's line
/// (#89 R8-03, R8-06).
#[test]
fn a_run_on_the_line_is_no_measurement_of_a_renamed_function() {
    let exported = [("other_export", 1, 30, 1), ("q", 1, 66, 0)];
    let wrapped = [
        ("probe::m::q", 3, 22, 0),
        ("<probe::A as probe::T>::q", 4, 1, 1),
    ];
    let beside_a_macro = |lib: &str| {
        let q = ("other_export", 1, column_of(lib, 1, "pub fn q", 0), 1);
        let macro_q = ("probe::m::q", 1, column_of(lib, 1, "pub fn q", 1), 0);
        json_report(&[q, macro_q], &[(1, 1)])
    };
    check(vec![
        (
            "exported",
            EXPORTED,
            json_report(&exported, &[(1, 1)]),
            &[("uncovered", "z")],
        ),
        (
            "wrapped",
            WRAPPED,
            json_report(&wrapped, &[(3, 1), (4, 1)]),
            &[],
        ),
        (
            "exported_beside_a_macro",
            EXPORTED_BESIDE_A_MACRO,
            beside_a_macro(EXPORTED_BESIDE_A_MACRO),
            &[],
        ),
        (
            "exported_behind_cfg_attr",
            EXPORTED_BEHIND_CFG_ATTR,
            beside_a_macro(EXPORTED_BEHIND_CFG_ATTR),
            &[],
        ),
    ]);
}

/// A run at a `{` below the header is its function's, for a free function
/// and a trait default too, and a function `#[no_mangle]` names is placed
/// like any other (#89 R8 review).
#[test]
fn a_run_at_a_brace_below_the_header_is_its_functions() {
    let at = |lib: &str, needle: &str| column_of(lib, 1, needle, 0);
    let unmangled = [
        ("q", 1, at(UNMANGLED, "pub fn q"), 0),
        ("probe::z", 1, at(UNMANGLED, "pub fn z"), 1),
    ];
    let unmangled_method = [
        ("q", 1, at(UNMANGLED_METHOD, "pub fn q"), 0),
        ("probe::q", 1, at(UNMANGLED_METHOD, "pub fn r#q"), 1),
    ];
    check(vec![
        (
            "free",
            FREE_BELOW,
            json_report(&[("probe::q", 2, 1, 0)], &[(2, 0)]),
            &[("uncovered", "q")],
        ),
        (
            "default",
            DEFAULT_BELOW,
            json_report(&[("<probe::A as probe::T>::q", 2, 1, 0)], &[(2, 0)]),
            &[("uncovered", "T::q")],
        ),
        (
            "unmangled",
            UNMANGLED,
            json_report(&unmangled, &[(1, 1)]),
            &[("uncovered", "q")],
        ),
        (
            "unmangled_method",
            UNMANGLED_METHOD,
            json_report(&unmangled_method, &[(1, 1)]),
            &[("uncovered", "S::q")],
        ),
    ]);
}

// TQ-005 judges each piece of logic where it is evaluated, by the count
// `llvm-cov` gives that place, not by its line: a branch that never ran on a
// line that did is untested logic. The segments are those `cargo llvm-cov`
// wrote for `POSITIONS`, a test calling each function once.

const POSITIONS: &str = "pub fn chain(x: u8) -> u8 {
    if x > 1 { 1 } else if x > 0 { 2 } else { 3 + x }
}
pub fn parse(s: &str) -> Option<u8> {
    let v: u8 = s.parse().ok()?;
    Some(v + 1)
}
pub fn both(x: u8, y: u8) -> bool {
    x > 0 && y * 2 > 1
}
pub fn matcher(x: u8) -> u8 {
    match x { 0 => 1, n => n * 2 }
}
#[test]
fn t() {
    assert_eq!(chain(2), 1);
    assert_eq!(parse(\"3\"), Some(4));
    assert!(!both(0, 1));
    assert_eq!(matcher(0), 1);
}
";

/// The segments `cargo llvm-cov` wrote for `POSITIONS`: line, column (bytes),
/// count, whether there is a count, a region entry, a gap.
const SEGMENTS: &str = "[1,1,1,true,true,false],[1,26,0,false,false,false],\
[2,8,1,true,true,false],[2,13,0,false,false,false],[2,16,1,true,true,false],\
[2,17,0,false,false,false],[2,28,0,true,true,false],[2,33,0,false,false,false],\
[2,36,0,true,true,false],[2,37,0,false,false,false],[2,47,0,true,true,false],\
[2,52,0,false,false,false],[3,1,1,true,true,false],[3,2,0,false,false,false],\
[4,1,1,true,true,false],[4,36,0,false,false,false],[5,17,1,true,true,false],\
[5,31,0,true,true,false],[5,32,0,false,false,false],[6,5,1,true,true,false],\
[6,16,0,false,false,false],[7,1,1,true,true,false],[7,2,0,false,false,false],\
[8,1,1,true,true,false],[8,34,0,false,false,false],[9,5,1,true,true,false],\
[9,10,0,false,false,false],[9,14,0,true,true,false],[9,23,0,false,false,false],\
[10,1,1,true,true,false],[10,2,0,false,false,false],[11,1,1,true,true,false],\
[11,28,0,false,false,false],[12,11,1,true,true,false],[12,12,0,false,false,false],\
[12,20,1,true,true,false],[12,21,0,false,false,false],[12,28,0,true,true,false],\
[12,33,0,false,false,false],[13,1,1,true,true,false],[13,2,0,false,false,false]";

/// The export of `POSITIONS` with `segments`, each function run once.
fn positions_report(segments: &str) -> String {
    let functions = [
        ("chain", 1),
        ("parse", 4),
        ("both", 8),
        ("matcher", 11),
        ("t", 15),
    ]
    .map(|(name, line)| (name, line, 1, 1));
    export(&[with_segments("src/lib.rs", &functions, segments)])
}

/// What never ran on a line that did: the `else if` and the `3 + x` behind
/// it, `y * 2` behind a `&&` that stopped at `x > 0`, the `n * 2` arm. A `?`
/// counts where its expression starts, not at the `?`, whose region is the
/// way out that never ran; the keyword of an `if` or a `match` has no
/// region at all, so its condition and its scrutinee are asked.
#[test]
fn logic_that_never_ran_on_a_line_that_did_is_untested() {
    assert_eq!(
        tq_findings(POSITIONS, &positions_report(SEGMENTS)),
        pairs(&[
            ("untested_logic", "both"),
            ("untested_logic", "chain"),
            ("untested_logic", "matcher"),
        ])
    );
}

/// The same lines all run: nothing is untested, and a place without a
/// count (`has_count` false) says nothing either.
#[test]
fn logic_where_everything_ran_is_tested() {
    let ran = SEGMENTS.replace(",0,true,", ",1,true,");
    assert_eq!(tq_findings(POSITIONS, &positions_report(&ran)), pairs(&[]));
}
