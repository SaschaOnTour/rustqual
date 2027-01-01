//! End to end: where TQ-003 starts and what it follows from test code that
//! is no test — a helper, a `const`, an alias in a body.

use super::test_reach::untested;
use crate::domain::findings::TqFindingKind;

/// Helpers of test code, and what TQ-003 reports untested beside them.
const HELPER_STARTS: &[(&str, &[&str])] = &[
        // Nothing calls the helper: no test runs it, it tests nothing.
        (
            "#[cfg(test)] fn unused() { B(1).q(); compute(); }",
            &["B::q", "compute"],
        ),
        // A test calls it.
        (
            "#[cfg(test)] fn fixture() { B(1).q(); compute(); }\n#[test] fn t() { fixture(); assert!(true); }",
            &[],
        ),
        // A trait implements it: its caller is not seen.
        (
            "#[cfg(test)] struct G;\n#[cfg(test)] impl Drop for G { fn drop(&mut self) { B(1).q(); compute(); } }",
            &[],
        ),
        // The linker keeps an export.
        (
            "#[cfg(test)] #[unsafe(no_mangle)] extern \"C\" fn hook() { B(1).q(); compute(); }",
            &[],
        ),
        // Code no one sees may call it (an `include!` in its file's test code).
        (
            "#[cfg(test)] mod tests { include!(\"cases.rs\"); fn helper() { crate::B(1).q(); crate::compute(); } }",
            &[],
        ),
        // Excused from DRY-002, it still may run.
        (
            "#[cfg(test)] #[allow(dead_code)] fn unused() { B(1).q(); compute(); }",
            &[],
        ),
        // A dead helper in a test module, one a live helper calls.
        (
            "#[cfg(test)] mod tests {\n  fn unused() { super::compute(); }\n  fn live() { super::B(1).q(); }\n  #[test] fn t() { live(); assert!(true); }\n}",
            &["compute"],
        ),
        // A chain of helpers nothing calls: the first is dead, the second
        // only it calls.
        (
            "#[cfg(test)] fn unused() { mid(); }\n#[cfg(test)] fn mid() { B(1).q(); compute(); }",
            &["B::q", "compute"],
        ),
        // A helper that calls itself and that nothing else calls.
        (
            "#[cfg(test)] #[allow(dead_code)] fn again(n: u8) { if n > 0 { again(n - 1) } compute(); }",
            &["B::q"],
        ),
        // One a constructor table the linker keeps holds.
        (
            "#[cfg(test)] extern \"C\" fn install() { compute(); }\n#[cfg(test)] #[used] #[unsafe(link_section = \".init_array\")] static INSTALL: extern \"C\" fn() = install;",
            &["B::q"],
        ),
        // One an attribute runs, also where production calls a namesake.
        (
            "mod p { pub fn setup() {} }\nfn run() { p::setup(); }\n#[cfg(test)] #[ctor::ctor] fn setup() { compute(); }",
            &["B::q", "p::setup"],
        ),
];

#[test]
fn a_helper_of_test_code_starts_the_search_only_where_something_unseen_may_run_it() {
    let production = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n\
        fn compute() -> u8 { 1 }\n\
        fn main() { B(1).q(); compute(); }\n";
    for (helpers, expected) in HELPER_STARTS {
        let found = untested(&format!("{production}{helpers}"));
        assert_eq!(found, *expected, "{helpers}");
    }
}

/// `compute` is called by production; what TQ-003 says about it when the
/// only code beside it that names it is a `const` nothing evaluates.
const NAMED_BY_A_CONST_ALONE: &[(&str, &str, &str, &[&str])] = &[
    // A `const` in a helper's body, the helper tested.
    (
        "local_in_helper",
        "pub fn fixture() -> u8 { const NEVER: fn() -> u8 = crate::compute; 1 }",
        "#[test] fn check() { assert_eq!(support::fixture(), 1); }",
        &["compute"],
    ),
    // An associated `const` of a helper type, no test at all.
    (
        "associated_in_helper",
        "pub struct Suit;\nimpl Suit { pub const NEVER: fn() -> u8 = crate::compute; }",
        "",
        &["compute"],
    ),
    // A test that calls through it does test it.
    (
        "associated_called",
        "pub struct Suit;\nimpl Suit { pub const NEVER: fn() -> u8 = crate::compute; }",
        "#[test] fn go() { assert_eq!((support::Suit::NEVER)(), 1); }",
        &[],
    ),
    // A `const` of a test module nothing names.
    (
        "test_module_const",
        "",
        "#[cfg(test)] mod t { const NEVER: fn() -> u8 = crate::compute; }",
        &["compute"],
    ),
    // A `const` in a test's own body is part of the test.
    (
        "in_the_test",
        "",
        "#[test] fn t() { const V: fn() -> u8 = compute; assert_eq!(V(), 1); }",
        &[],
    ),
];

#[test]
fn a_const_is_reached_through_its_name_alone() {
    for (case, helper, tests, expected) in NAMED_BY_A_CONST_ALONE {
        let lib = format!(
            "pub mod support;\npub fn compute() -> u8 {{ 1 }}\n\
             // qual:api\npub fn work() -> u8 {{ compute() }}\n{tests}"
        );
        let files = [("src/lib.rs", lib.as_str()), ("src/support.rs", *helper)];
        let result = super::helper_paths::analysed(&files, &["src/support.rs"]);
        let untested: Vec<String> = result
            .findings
            .test_quality
            .into_iter()
            .filter(|f| f.kind == TqFindingKind::Untested)
            .map(|f| f.function_name)
            .collect();
        assert_eq!(untested, *expected, "{case}");
    }
}

/// Aliases in helper bodies.
/// (case, helper file, tests, what TQ-003 reports). A call through a `use
/// … as` alias is a possible call of every original of that alias name in
/// the workspace: where two aliases share a name, or an alias a function's
/// name, the tests reach both (the exact answer, `compute` untested, needs
/// an index).
const ALIASES_IN_BODIES: &[(&str, &str, &str, &[&str])] = &[
    (
        "same_alias_in_two_helpers",
        "pub fn unused() -> u8 { use crate::compute as f; f() }\npub fn fixture() -> u8 { use crate::other as f; f() }",
        "",
        &[],
    ),
    (
        "two_aliases",
        "pub fn unused() -> u8 { use crate::compute as f; f() }\npub fn fixture() -> u8 { use crate::other as g; g() }",
        "",
        &["compute"],
    ),
    (
        "alias_named_like_a_function",
        "pub fn unused() -> u8 { use crate::compute as other; other() }",
        "#[test] fn ok() { assert_eq!(other(), 1); }",
        &[],
    ),
    (
        "the_alias_reached",
        "pub fn fixture() -> u8 { use crate::compute as f; f() }",
        "",
        &["other"],
    ),
];

#[test]
fn an_alias_is_any_of_its_originals_known_limit() {
    for (case, helper, tests, expected) in ALIASES_IN_BODIES {
        let lib = format!(
            "pub mod support;\npub fn compute() -> u8 {{ 1 }}\npub fn other() -> u8 {{ 1 }}\n\
             // qual:api\npub fn work() -> u8 {{ compute() + other() }}\n\
             #[test] fn check() {{ assert_eq!(support::fixture(), 1); }}\n{tests}"
        );
        let lib = match *case {
            "alias_named_like_a_function" => lib.replace("support::fixture()", "1"),
            _ => lib,
        };
        let files = [("src/lib.rs", lib.as_str()), ("src/support.rs", *helper)];
        let result = super::helper_paths::analysed(&files, &["src/support.rs"]);
        let untested: Vec<String> = result
            .findings
            .test_quality
            .into_iter()
            .filter(|f| f.kind == TqFindingKind::Untested)
            .map(|f| f.function_name)
            .collect();
        assert_eq!(untested, *expected, "{case}");
    }
}

/// The dead-code findings among `files`, as (name, kind).
fn dead_among(files: &[(&str, &str)]) -> Vec<(String, crate::domain::findings::DryFindingKind)> {
    use crate::domain::findings::DryFindingKind::{DeadCodeTestOnly, DeadCodeUncalled};
    let result = super::analysed_files(files);
    let dead = result.findings.dry.into_iter();
    let dead = dead.filter(|f| matches!(f.kind, DeadCodeUncalled | DeadCodeTestOnly));
    dead.map(|f| (f.function().unwrap_or_default().to_string(), f.kind))
        .collect()
}

#[test]
fn what_a_helper_of_the_tests_calls_is_used_by_tests() {
    // `run` calls itself, a ring; only a test's helper calls it.
    let files = [
        (
            "src/lib.rs",
            "pub fn run(n: u8) -> u8 { if n > 0 { run(n - 1) } else { 0 } }",
        ),
        (
            "tests/it.rs",
            "fn helper() -> u8 { probe::run(1) }\n#[test] fn t() { assert_eq!(helper(), 0); }",
        ),
    ];
    let dead = dead_among(&files);
    let uncalled = dead
        .iter()
        .filter(|(_, kind)| *kind == crate::domain::findings::DryFindingKind::DeadCodeUncalled);
    assert_eq!(uncalled.count(), 0, "{dead:?}");
}

#[test]
fn an_alias_under_a_cfg_may_mean_either_name() {
    // Without the feature `check` is the function beside the `use`.
    let code = "mod m { pub fn verify() -> u8 { 1 } }\n\
                #[cfg(feature = \"x\")] use crate::m::verify as check;\n\
                #[cfg(not(feature = \"x\"))] fn check() -> u8 { 2 }\n\
                // qual:api\npub fn run() -> u8 { check() }";
    assert_eq!(dead_among(&[("src/lib.rs", code)]), []);
}

#[test]
fn a_function_named_like_a_rename_is_neither_dead_nor_untested() {
    // `helpers()` may call the `fn` or go through the rename: a possible
    // call, so the `fn` is not dead, and the test reaching `run` tests it.
    for rename in [
        "use crate::util as helpers;",
        "use serde_json as helpers;",
        "use crate::util::Pair as helpers;",
    ] {
        let lib = format!(
            "mod util;\n{rename}\nfn helpers() -> u32 {{ util::value() }}\n\
             // qual:api\npub fn run() -> u32 {{ helpers() }}\n\
             #[cfg(test)] mod tests {{ #[test] fn runs() {{ assert_eq!(super::run(), 1); }} }}"
        );
        let files = [
            ("src/lib.rs", lib.as_str()),
            (
                "src/util.rs",
                "pub fn value() -> u32 { 1 }\npub struct Pair { pub x: u8 }",
            ),
        ];
        let result = super::analysed_files(&files);
        let dead = result.findings.dry.iter();
        let dead: Vec<_> = dead.filter_map(|f| f.function()).collect();
        let untested = result.findings.test_quality.iter();
        let untested: Vec<_> = untested
            .filter(|f| f.kind == TqFindingKind::Untested)
            .map(|f| f.function_name.as_str())
            .collect();
        assert_eq!((dead, untested), (vec![], vec![]), "{rename}");
    }
}

#[test]
fn a_call_through_a_rename_of_a_function_calls_no_namesake_elsewhere() {
    // Production calls `m::verify`, never `decoy::check`: nothing to test.
    let code = "pub mod m { pub fn verify() -> u8 { 1 } }\n\
                pub mod decoy { pub fn check() -> u8 { 2 } }\n\
                use crate::m::verify as check;\n\
                // qual:api\npub fn run() -> u8 { check() }\n\
                #[test] fn t() { assert_eq!(m::verify(), 1); }";
    let result = super::analysed_files(&[("src/lib.rs", code)]);
    let untested = result.findings.test_quality.iter();
    let untested: Vec<_> = untested
        .filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.function_name.as_str())
        .collect();
    assert_eq!(untested, Vec::<&str>::new());
}

#[test]
fn a_call_of_a_function_named_like_an_alias_is_no_certain_call_known_limit() {
    // Production runs `helpers`, no test does, but a `use … as` gives the
    // name `helpers` too: the call is a possible one only, and TQ-003 asks
    // for no test (a missed finding; an index would tell).
    let lib = "mod util;\nuse crate::util as helpers;\nfn helpers() -> u32 { 2 }\n\
               // qual:api\npub fn run() -> u32 { helpers() }\n\
               #[cfg(test)] mod tests { #[test] fn t() { assert_eq!(crate::util::value(), 1); } }";
    let files = [
        ("src/lib.rs", lib),
        ("src/util.rs", "pub fn value() -> u32 { 1 }"),
    ];
    let result = super::analysed_files(&files);
    let untested = result.findings.test_quality.iter();
    let untested: Vec<_> = untested
        .filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.function_name.as_str())
        .collect();
    assert_eq!(untested, Vec::<&str>::new());
}
