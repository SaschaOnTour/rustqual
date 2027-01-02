//! `[tests] helper_paths`: a helper is a user for the tests only once a test
//! reaches it, and no helper is its own user.

use super::helper_paths::analysed;
use crate::domain::findings::{DryFindingKind, TqFindingKind};

fn untested(result: &crate::report::AnalysisResult) -> Vec<String> {
    let tq = result.findings.test_quality.iter();
    let untested = tq.filter(|f| f.kind == TqFindingKind::Untested);
    untested.map(|f| f.function_name.clone()).collect()
}

fn dead(result: &crate::report::AnalysisResult) -> Vec<(String, DryFindingKind)> {
    let dry = result.findings.dry.iter();
    let dead = dry.filter(|f| {
        matches!(
            f.kind,
            DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadTypeUnused
        )
    });
    dead.map(|f| (f.common.message.clone(), f.kind)).collect()
}

const LIBRARY: &str = "pub mod support;
pub fn compute() -> u8 { 1 }
pub fn other() -> u8 { 0 }
// qual:api
pub fn run() -> u8 { compute() + other() }
";

#[test]
fn what_a_helper_no_test_reaches_uses_is_not_tested() {
    let helper = "pub fn fixture() -> u8 { crate::compute() }";
    let unrelated = format!("{LIBRARY}#[test] fn t() {{ assert_eq!(other(), 0); }}");
    let files = [
        ("src/lib.rs", unrelated.as_str()),
        ("src/support.rs", helper),
    ];
    assert_eq!(
        untested(&analysed(&files, &["src/support.rs"])),
        ["compute"]
    );
    let calls =
        format!("{LIBRARY}#[test] fn t() {{ assert_eq!(support::fixture() + other(), 1); }}");
    let files = [("src/lib.rs", calls.as_str()), ("src/support.rs", helper)];
    assert_eq!(
        untested(&analysed(&files, &["src/support.rs"])),
        Vec::<String>::new()
    );
}

#[test]
fn a_helper_that_only_uses_itself_is_dead() {
    // What a helper uses counts for the tests, so a helper calling itself
    // would be its own user: the ring check of DRY-002 judges it.
    let library = "pub mod support;\n// qual:api\npub fn run() {}\n";
    let helper = "pub fn count(x: u8) -> u8 { if x == 0 { 0 } else { count(x - 1) + 1 } }\n\
                  pub fn ping(x: u8) -> u8 { if x == 0 { 0 } else { pong(x - 1) } }\n\
                  pub fn pong(x: u8) -> u8 { ping(x) }\n";
    let files = [("src/lib.rs", library), ("src/support.rs", helper)];
    let found = dead(&analysed(&files, &["src/support.rs"]));
    let names: Vec<&str> = found.iter().map(|(m, _)| m.as_str()).collect();
    for name in ["count", "ping", "pong"] {
        assert!(
            names.iter().any(|m| m.contains(&format!("{name} "))),
            "{name}: {found:?}"
        );
    }
    // Once a test reaches the ring, it is in use.
    let tested = format!("{library}#[test] fn t() {{ assert_eq!(support::ping(2), 0); }}\n");
    let files = [("src/lib.rs", tested.as_str()), ("src/support.rs", helper)];
    let found = dead(&analysed(&files, &["src/support.rs"]));
    assert!(
        found
            .iter()
            .all(|(m, _)| !m.contains("ping") && !m.contains("pong")),
        "{found:?}"
    );
}

#[test]
fn what_an_excused_helper_calls_is_in_use() {
    let library = "pub mod support;\n// qual:api\npub fn run() {}\n";
    for helper in [
        "#[allow(dead_code)] pub fn kept() { inner(); }\npub fn inner() {}\n",
        "// qual:api\npub fn entry() { inner(); }\npub fn inner() {}\n",
        "pub fn _spare() { inner(); }\npub fn inner() {}\n",
        "#[no_mangle] pub extern \"C\" fn exported() { inner(); }\npub fn inner() {}\n",
        "pub fn orphan() { inner(); }\npub fn inner() {}\n",
    ] {
        let files = [("src/lib.rs", library), ("src/support.rs", helper)];
        let found = dead(&analysed(&files, &["src/support.rs"]));
        assert!(
            found.iter().all(|(m, _)| !m.contains("inner")),
            "{helper}: {found:?}"
        );
    }
}

#[test]
fn a_test_no_test_target_mounts_still_tests_known_limit() {
    // Without `Cargo.toml` a file `[[test]] path = "tests/main/mod.rs"` or
    // `autotests = false` declares cannot be told from an input of
    // trybuild: taking its tests for none invented untested findings
    // (ctrlc, time, contracts). So a test there still tests: missed only.
    let library = "pub fn calc() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { calc() }\n";
    let test = "#[test] fn t() { assert_eq!(app::calc(), 1); }";
    for place in ["tests/ui/case.rs", "tests/suite.rs"] {
        let files = [("src/lib.rs", library), (place, test)];
        assert_eq!(
            untested(&analysed(&files, &[])),
            Vec::<String>::new(),
            "{place}"
        );
    }
}

#[test]
fn a_helper_reached_unnamed_or_from_a_local_function_is_in_use() {
    let library = "pub mod support;\npub fn compute() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { compute() }\n";
    let cases = [
        (
            "pub struct Guard;\nimpl Drop for Guard { fn drop(&mut self) { cleanup(); } }\nfn cleanup() {}\n",
            "#[test] fn t() { let _g = support::Guard; assert_eq!(run(), 1); }",
        ),
        (
            "pub struct Gen(pub u8);\nimpl Iterator for Gen { type Item = u8; fn next(&mut self) -> Option<u8> { step(self) } }\nfn step(g: &mut Gen) -> Option<u8> { g.0 = g.0.checked_sub(1)?; Some(g.0) }\n",
            "#[test] fn t() { for x in support::Gen(2) { assert!(x < 2); } }",
        ),
        (
            "pub struct Fx;\nimpl std::fmt::Display for Fx { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(label()) } }\nfn label() -> &'static str { \"x\" }\n",
            "#[test] fn t() { assert_eq!(format!(\"{}\", support::Fx), \"x\"); }",
        ),
        (
            "pub fn fixture() -> u8 { crate::compute() }\n",
            "#[test] fn t() { fn local() -> u8 { support::fixture() } assert_eq!(local(), 1); }",
        ),
        (
            "pub fn outer() -> u8 { fn step() -> u8 { inner() } step() }\npub fn inner() -> u8 { crate::compute() }\n",
            "#[test] fn t() { assert_eq!(support::outer(), 1); }",
        ),
    ];
    for (helper, test) in cases {
        let code = format!("{library}{test}\n");
        let files = [("src/lib.rs", code.as_str()), ("src/support.rs", helper)];
        let found = dead(&analysed(&files, &["src/support.rs"]));
        assert!(found.is_empty(), "{helper}: {found:?}");
    }
}

/// Asserts that with `helper` as the helper file nothing is dead.
fn nothing_dead(library: &str, helper: &str) {
    let files = [("src/lib.rs", library), ("src/support.rs", helper)];
    let found = dead(&analysed(&files, &["src/support.rs"]));
    assert_eq!(found, Vec::<(String, DryFindingKind)>::new(), "{helper}");
}

#[test]
fn a_helper_reaching_a_ring_through_an_alias_in_its_body_keeps_it() {
    let library = "pub mod support;\n// qual:api\npub fn run() {}\n\
                   #[test] fn t() { assert_eq!(support::entry(), 0); }\n";
    for entry in [
        "pub fn entry() -> u8 { use self::deep::rec as w; w(3) }",
        "pub fn entry() -> u8 { { use self::deep::rec as w; w(3) } }",
        "pub fn entry() -> u8 { fn inner() -> u8 { use super::deep::rec as w; w(3) } inner() }",
    ] {
        let helper = format!(
            "mod deep {{ pub fn rec(x: u8) -> u8 {{ if x == 0 {{ 0 }} else {{ rec(x - 1) }} }} }}\n{entry}\n"
        );
        nothing_dead(library, &helper);
    }
}

#[test]
fn a_function_a_local_function_of_a_test_calls_is_used_by_tests() {
    // What a function declared in a test uses is a root of the ring graph,
    // as the test's own uses are; through an alias as well.
    for call in ["crate::deep::rec(2)", "{ use crate::deep::rec as w; w(2) }"] {
        let library = format!(
            "pub mod deep {{ pub fn rec(x: u8) -> u8 {{ if x == 0 {{ 0 }} else {{ rec(x - 1) }} }} }}\n\
             // qual:api\npub fn run() {{}}\n\
             #[test] fn t() {{ fn local() -> u8 {{ {call} }} assert_eq!(local(), 0); }}\n"
        );
        let result = analysed(&[("src/lib.rs", library.as_str())], &[]);
        let kinds: Vec<DryFindingKind> = result
            .findings
            .dry
            .iter()
            .filter(|f| f.common.message.contains("rec"))
            .map(|f| f.kind)
            .collect();
        assert_eq!(kinds, vec![DryFindingKind::DeadCodeTestOnly], "{call}");
    }
}

#[test]
fn what_unseen_code_of_a_helper_file_may_call_is_not_judged() {
    let library = "pub mod support;\n// qual:api\npub fn run() {}\n";
    for unseen in [
        "#[cfg(test)] mod tests { include!(\"cases.rs\"); }",
        "#[cfg(test)] mod tests { suite::generate_cases!(); }",
        "include!(concat!(env!(\"OUT_DIR\"), \"/cases.rs\"));",
    ] {
        let helper = format!("pub fn check(x: u8) -> bool {{ x < 3 }}\n{unseen}\n");
        nothing_dead(library, &helper);
    }
}

#[test]
fn what_a_helper_a_test_reaches_calls_through_a_local_alias_is_tested() {
    let library = "pub mod support;\npub fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    let call = "#[test] fn check() { assert_eq!(support::fixture(), 1); }\n";
    for (helper, test) in [
        ("pub fn fixture() -> u8 { use crate::compute as x; x() }", call),
        ("pub fn fixture() -> u8 { fn next() -> u8 { use crate::compute as x; x() } next() }", call),
        (
            "pub struct Suit;\nimpl Suit { pub fn fixture() -> u8 { use crate::compute as x; x() } }",
            "#[test] fn t() { assert_eq!(support::Suit::fixture(), 1); }\n",
        ),
        (
            "pub fn fixture() -> u8 { crate::compute() }",
            "#[test] fn check() { fn run() -> u8 { use crate::support::fixture as x; x() } assert_eq!(run(), 1); }\n",
        ),
    ] {
        let library = format!("{library}{test}");
        let files = [("src/lib.rs", library.as_str()), ("src/support.rs", helper)];
        let result = analysed(&files, &["src/support.rs"]);
        assert_eq!(untested(&result), Vec::<String>::new(), "{helper} / {test}");
    }
    // A helper no test reaches tests nothing through its alias.
    let helper = "pub fn fixture() -> u8 { use crate::compute as x; x() }";
    let files = [("src/lib.rs", library), ("src/support.rs", helper)];
    assert_eq!(
        untested(&analysed(&files, &["src/support.rs"])),
        vec!["compute".to_string()]
    );
}

#[test]
fn a_constant_of_a_helper_file_tests_only_where_a_test_names_it() {
    let library = "pub mod support;\npub const fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    let unnamed = [
        "pub static F: fn() -> u8 = crate::compute;",
        "pub const F: u8 = crate::compute();",
    ];
    for helper in unnamed {
        let files = [("src/lib.rs", library), ("src/support.rs", helper)];
        let result = analysed(&files, &["src/support.rs"]);
        assert_eq!(untested(&result), vec!["compute".to_string()], "{helper}");
    }
    let test = "#[test] fn check() { assert_eq!(support::F, 1); }\n";
    let library = format!("{library}{test}");
    let helper = "pub const F: u8 = crate::compute();";
    let files = [("src/lib.rs", library.as_str()), ("src/support.rs", helper)];
    assert_eq!(
        untested(&analysed(&files, &["src/support.rs"])),
        Vec::<String>::new()
    );
}

#[test]
fn a_helper_file_body_a_test_reaches_without_naming_it_tests_what_it_calls() {
    let library = "pub mod support;\npub const fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    for (helper, test) in [
        (
            "pub struct Fx(pub u8);\nimpl Default for Fx { fn default() -> Self { Fx(crate::compute()) } }",
            "#[test] fn check() { let f: support::Fx = Default::default(); assert_eq!(f.0, 1); }",
        ),
        (
            "pub struct G;\nimpl Drop for G { fn drop(&mut self) { crate::compute(); } }\npub fn guard() -> G { G }",
            "#[test] fn check() { let _g = support::guard(); assert_eq!(1, 1); }",
        ),
        (
            "pub static F: fn() -> u8 = crate::compute;",
            "use support::F;\n#[test] fn check() { assert_eq!((support::F)(), F()); }",
        ),
        (
            "pub const FNS: [fn() -> u8; 1] = [crate::compute];",
            "#[test] fn check() { for f in support::FNS { assert_eq!(f(), 1); } }",
        ),
    ] {
        let library = format!("{library}{test}\n");
        let files = [("src/lib.rs", library.as_str()), ("src/support.rs", helper)];
        let result = analysed(&files, &["src/support.rs"]);
        assert_eq!(untested(&result), Vec::<String>::new(), "{helper}");
    }
}
