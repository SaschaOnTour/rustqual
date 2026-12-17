//! End to end: what a function used only as a value means for dead code,
//! TQ-003 and the stale-marker check, which read the same names differently.

use super::analysed_as;
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::{DryFindingKind, TqFindingKind};
use crate::report::AnalysisResult;

/// The DRY-002 and TQ-003 findings, as `(dead, untested)` line numbers.
fn dead_and_untested(analysis: &AnalysisResult) -> (Vec<usize>, Vec<usize>) {
    let dead = analysis
        .findings
        .dry
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly
            )
        })
        .map(|f| f.common.line)
        .collect();
    let untested = analysis
        .findings
        .test_quality
        .iter()
        .filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.common.line)
        .collect();
    (dead, untested)
}

#[test]
fn a_function_tests_run_through_a_table_is_neither_dead_nor_untested() {
    // `run` is tested and calls `work` through `TABLE`. The call graph has no
    // edge through a static, so counting the table as a production call would
    // report `work` as untested.
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nstatic TABLE: [fn() -> u8; 1] = [work];\n\
         fn run() -> u8 { TABLE[0]() }\nfn main() { run(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { assert_eq!(super::run(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_function_serde_calls_is_neither_dead_nor_untested() {
    // No call edge leads from a test through derived code either.
    let analysis = analysed_as(
        "src/main.rs",
        "fn port() -> u16 { 1 }\nstruct C { #[serde(default = \"port\")] p: u16 }\nfn main() {}",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_local_sharing_a_dead_functions_name_leaves_it_dead() {
    // The reason every bare path could not simply count: `config` the local
    // must neither revive `fn config` nor turn the finding into "untested".
    let analysis = analysed_as(
        "src/main.rs",
        "fn config() -> u8 { 1 }\nfn main() { let config = 2; let x = config; drop(x + 1); }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![1], vec![]));
}

#[test]
fn a_test_using_a_function_as_a_value_tests_it() {
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nfn main() { work(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { let f: fn() -> u8 = super::work; assert_eq!(f(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_test_that_runs_a_function_only_as_a_value_tests_something() {
    let no_sut = |body: &str| {
        let code = format!(
            "fn work() -> u8 {{ 1 }}\nfn main() {{ work(); }}\n\
             #[cfg(test)]\nmod t {{ use super::*; fn id(work: u8) -> u8 {{ work }} \
             #[test] fn t() {{ {body} }} }}"
        );
        let analysis = analysed_as("src/main.rs", &code);
        let found = &analysis.findings.test_quality;
        found.iter().any(|f| f.kind == TqFindingKind::NoSut)
    };
    for body in [
        "let f: fn() -> u8 = super::work; assert_eq!(f(), 1);",
        "for f in [work] { assert_eq!(f(), 1); }",
        "for f in vec![work] { assert_eq!(f(), 1); }",
        "assert_eq!(apply(work), 1);",
    ] {
        assert!(!no_sut(body), "{body}");
    }
    // Here `work` is a local.
    for body in [
        "let work = 1; assert_eq!(work, 1);",
        "for work in [1] { assert_eq!(work, 1); }",
    ] {
        assert!(no_sut(body), "{body}");
    }
}

/// A library file and an integration test that puts its functions in a table.
fn analysed_with_integration_test(lib: &str, table: &str) -> AnalysisResult {
    let test = format!(
        "static TABLE: &[fn() -> u8] = &[{table}];\n#[test]\nfn t() {{ assert_eq!(TABLE[0](), 1); }}"
    );
    let parsed = [("src/lib.rs", lib), ("tests/it.rs", test.as_str())]
        .map(|(path, code)| {
            let syntax = syn::parse_file(code).unwrap();
            (path.to_string(), code.to_string(), syntax)
        })
        .to_vec();
    run_analysis(parsed, &Config::default())
}

#[test]
fn a_table_in_an_integration_test_is_a_test_use() {
    let analysis = analysed_with_integration_test(
        "pub fn work() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { work() }",
        "krate::work, krate::run",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
    let marked =
        analysed_with_integration_test("// qual:api\npub fn work() -> u8 { 1 }", "krate::work");
    let orphans = &marked.findings.orphan_suppressions;
    assert!(orphans.is_empty(), "{orphans:?}");
}

#[test]
fn a_local_passed_on_leaves_a_dead_function_dead_not_untested() {
    let analysis = analysed_as(
        "src/main.rs",
        "fn config() -> u8 { 1 }\nfn main() { let config = String::new(); drop(config); }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![1], vec![]));
}

#[test]
fn parentheses_around_a_callback_change_nothing() {
    let judged = |argument: &str| {
        let code = format!("fn work() {{}}\nfn main() {{ each({argument}); }}");
        dead_and_untested(&analysed_as("src/main.rs", &code))
    };
    assert_eq!(judged("work"), (vec![], vec![1]));
    assert_eq!(judged("(work)"), judged("work"));
}

/// Production calls `work`; the test uses it only in a way that is uncertain.
const PERHAPS_TESTED: &[(&str, &str)] = &[
    ("a list", "for f in vec![super::work] { f(); }"),
    (
        "foreign syntax",
        "let t = phf_map! { \"a\" => super::work }; t(); ",
    ),
    (
        "an alias",
        "use super::work as w; for f in vec![w] { f(); }",
    ),
];

#[test]
fn a_function_a_test_perhaps_uses_is_not_untested() {
    for (label, body) in PERHAPS_TESTED {
        let code = format!(
            "fn work() {{}}\nfn main() {{ work(); }}\n\
             #[cfg(test)]\nmod t {{ #[test] fn t() {{ {body} }} }}"
        );
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![]), "{label}");
    }
}

#[test]
fn a_call_a_test_reaches_through_a_macro_is_tested() {
    // What counts as production's call must lead there from the tests as well.
    for call in ["work(1)", "work::<u8>(1)", "Wrap { f: 1 }"] {
        let code = format!(
            "fn work<T>(t: T) -> T {{ t }}\nfn Wrap(f: u8) -> u8 {{ f }}\n\
             fn run() -> u8 {{ cfg_if! {{ if #[cfg(unix)] {{ {call} }} else {{ 1 }} }} }}\n\
             fn main() {{ run(); work(2); Wrap(1); }}\n\
             #[cfg(test)]\nmod t {{ #[test] fn t() {{ assert_eq!(super::run(), 1); }} }}"
        );
        let (dead, untested) = dead_and_untested(&analysed_as("src/main.rs", &code));
        let called = if call.starts_with("work") { 1 } else { 2 };
        assert_eq!(dead, Vec::<usize>::new(), "{call}");
        assert!(!untested.contains(&called), "{call}: {untested:?}");
    }
}

#[test]
fn a_component_production_renders_needs_a_test() {
    for user in [
        "rsx! { Work { x: 1 } }",
        "rsx! { div { Work { x: 1 } } }",
        "rsx! { Work::<u8> {} }",
    ] {
        let code = format!("fn Work() {{}}\nfn main() {{ {user}; }}");
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![1]), "{user}");
    }
}

#[test]
fn a_function_production_calls_needs_a_test() {
    // Called by name or handed on: both are calls for TQ-003, not values.
    // In a macro too, even where its tokens read as nothing.
    for user in [
        "work();",
        "xs().for_each(work);",
        "println!(\"{}\", work());",
        "routes! { GET \"/x\" work() }",
        "(work)();",
        // The macro before it binds nothing.
        "println!(\"{work}\", work = 1); work();",
        "assert!(work); work();",
        // Between pieces of syntax that is not Rust.
        "select! { v = fut => { work() } _ = tick() => {} }",
        "let t = ext::map! { \"a\" => wrap(work()) };",
        "let t = ext::map! { work(a): 1 };",
        "view! { <div prop:value=work() id=\"x\"> <Icon/> </div> }",
        "view! { <div prop:value=crate::work() id=\"x\"> <Icon/> </div> }",
        "macro_rules! run { ($f:ident) => { $f() } } run!(work);",
        "macro_rules! run { ($x:expr) => { work($x) } } run!(1);",
        "let t = ext::map! { \"a\" => run!(work) }; macro_rules! run { ($f:ident) => { $f() } }",
    ] {
        let code = format!("fn work() {{}}\nfn main() {{ {user} }}");
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![1]), "{user}");
    }
}
