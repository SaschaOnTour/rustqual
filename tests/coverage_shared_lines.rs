//! A run of another function on the same line is no measurement of a
//! function (#89 R8): a JSON export's runs are placed by where they start,
//! lcov's by key and line, and what the report holds no run of is not
//! judged.

mod coverage_support;

use coverage_support::{json_report, pairs, tq_findings};

/// An lcov report of `src/lib.rs`: each function as `(symbol, FN line,
/// hits)`, each line as `(line, hits)`.
fn lcov_report(functions: &[(&str, usize, u64)], lines: &[(usize, u64)]) -> String {
    let mut text = String::from("SF:src/lib.rs\n");
    functions.iter().for_each(|(name, line, _)| {
        text.push_str(&format!("FN:{line},{name}\n"));
    });
    functions.iter().for_each(|(name, _, hits)| {
        text.push_str(&format!("FNDA:{hits},{name}\n"));
    });
    lines.iter().for_each(|(line, hits)| {
        text.push_str(&format!("DA:{line},{hits}\n"));
    });
    text.push_str("end_of_record\n");
    text
}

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
/// `#[unsafe(no_mangle)]` (Rust 2024): `q`'s symbol is the linker name `q`.
const UNMANGLED: &str = "#[unsafe(no_mangle)]pub fn q()->u8{1} pub fn z()->u8{2}\n\
                         #[test]fn check(){assert_eq!(z(),2);}\n";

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
/// function: one compiled out of the test build (`cfg(not(test))`, also as
/// `r#q` beside `q`), one `#[export_name]` renames, one whose `{` stands
/// below a function a macro writes on its header's line (#89 R8-03, R8-04,
/// R8-06, R8-12). lcov places a run by key and line.
#[test]
fn an_lcov_run_of_another_function_on_the_line_is_no_measurement() {
    let other = ("probe::other", 3, 1);
    let wrapped = [("probe::m::q", 3, 0), ("<probe::A as probe::T>::q", 4, 1)];
    check(vec![
        (
            "raw",
            RAW,
            lcov_report(&[("probe::q", 1, 0), other], &[(1, 0), (3, 1)]),
            &[],
        ),
        (
            "raw_in_tests",
            RAW_IN_TESTS,
            lcov_report(&[("probe::q", 1, 0), other], &[(1, 0), (3, 1)]),
            &[],
        ),
        // Linker symbols: an `#[export_name]` may spell any name, so a
        // Rust function takes none of them (JSON places them by position).
        (
            "exported",
            EXPORTED,
            lcov_report(&[("other_export", 1, 1), ("q", 1, 0)], &[(1, 1)]),
            &[],
        ),
        // Nor the run of a Rust function of its name: its own run is never
        // one (#89 R9 differential).
        (
            "exported_beside_a_macro",
            EXPORTED_BESIDE_A_MACRO,
            lcov_report(&[("other_export", 1, 1), ("probe::m::q", 1, 0)], &[(1, 1)]),
            &[],
        ),
        (
            "exported_behind_cfg_attr",
            EXPORTED_BEHIND_CFG_ATTR,
            lcov_report(&[("other_export", 1, 1), ("probe::m::q", 1, 0)], &[(1, 1)]),
            &[],
        ),
        (
            "logic",
            LOGIC,
            lcov_report(&[("probe::m::z", 1, 0), other], &[(1, 0), (3, 1)]),
            &[("uncovered", "m::z")],
        ),
        (
            "wrapped",
            WRAPPED,
            lcov_report(&wrapped, &[(3, 1), (4, 1)]),
            &[],
        ),
    ]);
}

/// The same with a JSON export, which places a run by where it starts,
/// whatever its symbol says. Positions as a real export gives them.
#[test]
fn a_json_run_of_another_function_on_the_line_is_no_measurement() {
    let exported = [("other_export", 1, 30, 1), ("q", 1, 66, 0)];
    let logic = [("probe::m::z", 1, 65, 0), ("probe::other", 3, 1, 1)];
    let wrapped = [
        ("probe::m::q", 3, 22, 0),
        ("<probe::A as probe::T>::q", 4, 1, 1),
    ];
    check(vec![
        (
            "exported",
            EXPORTED,
            json_report(&exported, &[(1, 1)]),
            &[("uncovered", "z")],
        ),
        (
            "logic",
            LOGIC,
            json_report(&logic, &[(1, 0), (3, 1)]),
            &[("uncovered", "m::z")],
        ),
        (
            "wrapped",
            WRAPPED,
            json_report(&wrapped, &[(3, 1), (4, 1)]),
            &[],
        ),
    ]);
}

/// A run at a `{` below the header is its function's, for a free function
/// and a trait default too, and `#[unsafe(no_mangle)]` gives a function its
/// linker name as `#[no_mangle]` does (#89 R8 review).
#[test]
fn a_run_at_a_brace_below_the_header_is_its_functions() {
    check(vec![
        (
            "free_lcov",
            FREE_BELOW,
            lcov_report(&[("probe::q", 2, 0)], &[(2, 0)]),
            &[("uncovered", "q")],
        ),
        (
            "free_json",
            FREE_BELOW,
            json_report(&[("probe::q", 2, 1, 0)], &[(2, 0)]),
            &[("uncovered", "q")],
        ),
        (
            "default_lcov",
            DEFAULT_BELOW,
            lcov_report(&[("probe::T::q", 2, 0)], &[(2, 0)]),
            &[("uncovered", "T::q")],
        ),
        (
            "unmangled",
            UNMANGLED,
            lcov_report(&[("q", 1, 0), ("probe::z", 1, 1)], &[(1, 1)]),
            &[("uncovered", "q")],
        ),
        (
            "unmangled_method",
            UNMANGLED_METHOD,
            lcov_report(&[("q", 1, 0), ("probe::q", 1, 1)], &[(1, 1)]),
            &[("uncovered", "S::q")],
        ),
    ]);
}
