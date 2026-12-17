//! End to end: what a function used only as a value means for dead code,
//! TQ-003 and the stale-marker check, which read the same names differently.

use super::{analysed_as, analysed_files};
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

/// A library file and an integration test that puts its functions in a table.
fn analysed_with_integration_test(lib: &str, table: &str) -> AnalysisResult {
    let test = format!(
        "static TABLE: &[fn() -> u8] = &[{table}];\n#[test]\nfn t() {{ assert_eq!(TABLE[0](), 1); }}"
    );
    analysed_files(&[("src/lib.rs", lib), ("tests/it.rs", &test)])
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
    (
        "handed to an own macro",
        "macro_rules! check { ($p:expr) => { let f = $p; f() } } check!(super::work);",
    ),
    (
        "handed by its bare name to an own macro",
        "use super::work; macro_rules! check { ($p:expr) => { let f = $p; f() } } check!(work);",
    ),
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
fn a_path_into_the_standard_library_names_no_function_of_the_workspace() {
    let judged = |user: &str, rest: &str| {
        let code = format!("fn swap() {{}}\nfn main() {{ {user} }}\n{rest}");
        dead_and_untested(&analysed_as("src/main.rs", &code))
    };
    assert_eq!(
        judged("core::<u8>();", "fn core<T>() {}"),
        (vec![1], vec![3])
    );
    for user in [
        "std::mem::swap(&mut a(), &mut b());",
        "::core::mem::swap::<u8>(&mut a(), &mut b());",
        "let f = alloc::swap;",
        "each(std::mem::swap);",
    ] {
        assert_eq!(judged(user, ""), (vec![1], vec![]), "{user}");
    }
    // A trait's method may be one the workspace implements: no finding either way.
    assert_eq!(
        judged("std::io::Read::swap(&mut a());", ""),
        (vec![], vec![])
    );
    // Here it is the workspace's own.
    for own in ["mod core;", "use crate::engine as core;"] {
        assert_eq!(judged("core::swap();", own), (vec![], vec![1]), "{own}");
    }
    // Declaring the crate does not make it one of the workspace.
    for declared in ["extern crate alloc;", "extern crate core as alloc;"] {
        assert_eq!(
            judged("alloc::mem::swap();", declared),
            (vec![1], vec![]),
            "{declared}"
        );
    }
}

#[test]
fn a_crate_of_the_workspace_may_be_called_core() {
    let judged = |library: &str| {
        dead_and_untested(&analysed_files(&[
            (library, "pub fn load() {}"),
            ("crates/app/src/main.rs", "fn main() { core::load(); }"),
        ]))
    };
    assert_eq!(judged("crates/core/src/lib.rs"), (vec![], vec![1]));
    assert_eq!(judged("core/src/lib.rs"), (vec![], vec![1]));
    for other in ["crates/score/src/lib.rs", "crates/core/src/main.rs"] {
        assert_eq!(judged(other), (vec![1], vec![]), "{other}");
    }
}

#[test]
fn a_macro_of_the_standard_library_binds_no_name() {
    // After another macro `work` might be a local, and nothing is reported.
    let judged = |name: &str| {
        let code = format!("fn work() {{}}\nfn main() {{ {name}!(work, 1); work(); }}");
        dead_and_untested(&analysed_as("src/main.rs", &code))
    };
    let names = "assert assert_eq assert_ne cfg dbg debug_assert debug_assert_eq debug_assert_ne \
                 eprint eprintln format matches panic print println stringify todo unimplemented \
                 unreachable vec write writeln std::println";
    for name in names.split_whitespace() {
        assert_eq!(judged(name), (vec![], vec![1]), "{name}");
    }
    assert_eq!(judged("bind"), (vec![], vec![]));
}

#[test]
fn a_struct_literal_does_not_call_the_function_of_that_name() {
    for user in [
        "let w = Work { x: 1 };",
        "let v = vec![Work { x: 1 }];",
        "let e = E::Work { x: 1 };",
    ] {
        let code = format!("fn Work() {{}}\nfn main() {{ {user} }}");
        let (_, untested) = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(untested, Vec::<usize>::new(), "{user}");
    }
    let code = "fn Work() {}\nfn main() { let w = Work { x: 1 }; }";
    let judged = dead_and_untested(&analysed_as("src/main.rs", code));
    assert_eq!(judged, (vec![1], vec![]));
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
        "macro_rules! run { ($f:ident) => { $f::<u8>() } } run!(work);",
        "macro_rules! run { ($x:expr) => { work($x) } } run!(1);",
        "let t = ext::map! { \"a\" => run!(work) }; macro_rules! run { ($f:ident) => { $f() } }",
    ] {
        let code = format!("fn work() {{}}\nfn main() {{ {user} }}");
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![1]), "{user}");
    }
}
