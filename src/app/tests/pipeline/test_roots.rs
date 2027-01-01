//! End to end: what runs test code without a call rustqual sees — a `main`
//! of a test without the harness, a constructor table — and a call through
//! a rename whose original a module shares its name with.

use crate::domain::findings::TqFindingKind;

/// The names TQ-003 reports untested, and whether any test is reported as
/// reaching nothing, among `files`.
fn tq_among(files: &[(&str, &str)]) -> (Vec<String>, bool) {
    let result = super::analysed_files(files);
    let tq = result.findings.test_quality.iter();
    let untested = tq.clone().filter(|f| f.kind == TqFindingKind::Untested);
    let no_sut = tq.clone().any(|f| f.kind == TqFindingKind::NoSut);
    (untested.map(|f| f.function_name.clone()).collect(), no_sut)
}

/// A function a test reaches through a rename, where a module or a crate
/// elsewhere has the original's name: both may be meant.
const RENAMES_OF_AMBIGUOUS_NAMES: &[&str] = &[
    "pub mod parse { pub fn inner() -> u8 { 1 } }\n\
     mod text { pub(crate) fn parse(s: &str) -> usize { s.len() + 1 } }\n\
     pub fn entry() -> usize { use crate::text::parse as p; p(\"x\") + usize::from(crate::parse::inner()) }\n\
     // qual:api\npub fn other() -> usize { crate::text::parse(\"yy\") }\n\
     #[cfg(test)] mod tests { #[test] fn entry_works() { assert_eq!(super::entry(), 3); } }",
    "use log::hello;\n\
     mod sink { pub(crate) fn log(s: &str) -> usize { s.len() + 1 } }\n\
     pub fn entry() -> usize { use crate::sink::log as emit; emit(\"x\") + hello() }\n\
     // qual:api\npub fn other() -> usize { crate::sink::log(\"yy\") }\n\
     #[cfg(test)] mod tests { #[test] fn entry_works() { assert_eq!(super::entry(), 3); } }",
    "pub mod parse { pub fn inner() -> u8 { 1 } }\n\
     pub mod text { pub fn parse(s: &str) -> usize { s.len() + 1 } }\n\
     // qual:api\npub fn other() -> usize { crate::text::parse(\"yy\") + usize::from(parse::inner()) }\n\
     #[cfg(test)] mod tests { #[test] fn parse_works() { use crate::text::parse as p; assert_eq!(p(\"x\"), 2); } }",
];

#[test]
fn a_rename_of_a_name_a_module_shares_may_mean_the_function() {
    for code in RENAMES_OF_AMBIGUOUS_NAMES {
        let (untested, no_sut) = tq_among(&[("src/lib.rs", code)]);
        let renamed = untested
            .iter()
            .any(|f| f == "text::parse" || f == "sink::log");
        assert!(!renamed && !no_sut, "{code}: {untested:?} {no_sut}");
    }
}

#[test]
fn the_main_of_a_test_without_the_harness_starts_the_search() {
    // A `main` of the library is called too: that does not hide the test's.
    let files = [
        (
            "src/lib.rs",
            "pub fn compute(x: u32) -> u32 { if x > 3 { x * 2 } else { x + 1 } }\n\
             pub fn main() { println!(\"{}\", compute(9)); }",
        ),
        ("src/main.rs", "fn main() { probe::main(); }"),
        (
            "tests/custom.rs",
            "fn check() { assert!(probe::compute(3) > 0); }\nfn main() { check(); }",
        ),
    ];
    assert_eq!(tq_among(&files).0, Vec::<String>::new());
}

#[test]
fn a_constructor_table_in_a_block_of_test_code_runs_what_it_holds() {
    let files = [
        (
            "src/lib.rs",
            "pub fn compute(x: u32) -> u32 { if x > 3 { x * 2 } else { x + 1 } }\n\
             // qual:api\npub fn run() -> u32 { compute(9) }",
        ),
        (
            "tests/x.rs",
            "extern \"C\" fn init() { assert!(probe::compute(3) > 0); }\n\
             const _: () = { #[used] #[link_section = \".init_array\"] static INIT: extern \"C\" fn() = init; };\n\
             #[test] fn t() { assert_eq!(1 + 1, 2); }",
        ),
    ];
    assert_eq!(tq_among(&files).0, Vec::<String>::new());
}

/// The names TQ-003 reports untested among `files`, under `config`.
fn untested_under(files: &[(&str, &str)], config: &crate::config::Config) -> Vec<String> {
    let result = crate::app::pipeline::run_analysis(super::parsed(files), config);
    let tq = result.findings.test_quality.into_iter();
    let untested = tq.filter(|f| f.kind == TqFindingKind::Untested);
    untested.map(|f| f.function_name).collect()
}

/// Helpers of test code no test calls run nothing, however they call one
/// another or themselves.
const DEAD_HELPERS: &[&str] = &[
    "#[cfg(test)] mod t { fn helper(n: u8) -> u8 { if n == 0 { crate::compute() } else { helper(n - 1) } } }",
    "#[cfg(test)] mod t { fn ping(n: u8) -> u8 { if n == 0 { crate::compute() } else { pong(n - 1) } }\n\
     fn pong(n: u8) -> u8 { ping(n) } }",
    "#[cfg(test)] mod t { fn unused() { crate::compute(); } }",
];

#[test]
fn a_helper_no_test_calls_tests_nothing_whatever_checks_are_on() {
    let production =
        "pub fn compute() -> u8 { if true { 1 } else { 2 } }\nfn main() { compute(); }\n";
    let mut quiet = crate::config::Config::default();
    quiet.duplicates.detect_dead_code = false;
    for helpers in DEAD_HELPERS {
        let code = format!("{production}{helpers}");
        let files = [("src/lib.rs", code.as_str())];
        for config in [&crate::config::Config::default(), &quiet] {
            let untested = untested_under(&files, config);
            assert!(
                untested.contains(&"compute".to_string()),
                "{helpers}: {untested:?}"
            );
        }
    }
}

#[test]
fn a_const_in_a_test_is_part_of_the_test_known_limit() {
    // `F` is never used, yet the test counts as reaching `compute` through
    // it (a missed finding; the unused `F` is reported dead).
    let code = "pub fn compute() -> u8 { if true { 1 } else { 2 } }\nfn main() { compute(); }\n\
                #[test] fn ok() { const F: fn() -> u8 = crate::compute; assert_eq!(1, 1); }";
    let (untested, no_sut) = tq_among(&[("src/lib.rs", code)]);
    assert!(untested.is_empty() && !no_sut, "{untested:?} {no_sut}");
}
