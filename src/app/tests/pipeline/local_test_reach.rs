//! A function declared in a test runs only if something calls it: what it
//! calls is reached from the test through that call alone (#89 R3-05). Two
//! functions of one name declared in different bodies are two functions
//! (#89 R3-13).

use super::test_reach::untested;

/// `main` calls `target` and `other`; the only test checks `other` and
/// declares `item` beside it.
fn beside_the_test(item: &str, rest: &str) -> String {
    format!(
        "fn target() -> u8 {{ 1 }}\nfn other() -> u8 {{ 2 }}\npub struct S;\n\
         fn main() {{ let _ = target() + other(); }}\n\
         #[test] fn unit() {{ {item} {rest} assert_eq!(other(), 2); }}\n"
    )
}

#[test]
fn an_uncalled_function_in_a_test_tests_nothing() {
    for item in [
        "fn unused() -> u8 { target() }",
        "struct L; impl L { fn unused(&self) -> u8 { target() } }",
        "fn outer() -> u8 { fn inner() -> u8 { target() } 1 }",
    ] {
        let found = untested(&beside_the_test(item, ""));
        assert_eq!(found, ["target"], "{item}");
    }
}

#[test]
fn a_called_function_in_a_test_tests_what_it_calls() {
    for (item, call) in [
        ("fn used() -> u8 { target() }", "let _ = used();"),
        (
            "struct L; impl L { fn used(&self) -> u8 { target() } }",
            "let _ = L.used();",
        ),
        (
            "fn outer() -> u8 { fn inner() -> u8 { target() } inner() }",
            "let _ = outer();",
        ),
    ] {
        let found = untested(&beside_the_test(item, call));
        assert!(found.is_empty(), "{item}: {found:?}");
    }
}

/// `run` and `other` each declare a `leaf`; `tested` names what the test
/// calls.
fn two_leaves(tested: &str) -> String {
    format!(
        "fn run(x: u8) -> u8 {{ fn leaf(x: u8) -> u8 {{ if x > 1 {{ x }} else {{ 0 }} }} leaf(x) }}\n\
         fn other(x: u8) -> u8 {{ fn leaf(x: u8) -> u8 {{ if x > 2 {{ x }} else {{ 1 }} }} leaf(x) }}\n\
         fn main() {{ let _ = run(1) + other(2); }}\n\
         #[test] fn unit() {{ assert_eq!({tested}, 1); }}\n"
    )
}

#[test]
fn a_test_of_one_local_function_tests_no_namesake_in_another_body() {
    let found = untested(&two_leaves("other(1)"));
    assert_eq!(
        found.iter().filter(|f| *f == "leaf").count(),
        1,
        "{found:?}"
    );
    assert!(found.contains(&"run".to_string()), "{found:?}");
    // The untested `leaf` is the one in `run`, on the first line.
    let analysis = super::analysed_as("src/main.rs", &two_leaves("other(1)"));
    let untested_leaf = |f: &&crate::domain::findings::TqFinding| {
        f.kind == crate::domain::findings::TqFindingKind::Untested && f.function_name == "leaf"
    };
    let tq = analysis.findings.test_quality.iter();
    let lines: Vec<usize> = tq.filter(untested_leaf).map(|f| f.common.line).collect();
    assert_eq!(lines, [1]);
    let both = untested(&two_leaves("other(1) + run(1) - 1"));
    assert!(both.is_empty(), "{both:?}");
}

#[test]
fn a_local_function_nobody_calls_is_dead_beside_a_called_namesake() {
    let code = "// qual:api\npub fn run() -> u8 {\n    fn leaf() -> u8 { 1 }\n    2\n}\n\
                // qual:api\npub fn other() -> u8 {\n    fn leaf() -> u8 { 1 }\n    leaf()\n}\n";
    assert_eq!(super::dead_and_stale(code), (1, 0));
}

/// Two functions of one name in one block are variants under different
/// `cfg`s: a call may mean either, so neither is dead.
#[test]
fn variants_of_a_local_function_are_both_called() {
    let code = "// qual:api\npub fn run() -> u8 {\n    #[cfg(feature = \"a\")]\n    fn imp() -> u8 { 1 }\n\
                #[cfg(not(feature = \"a\"))]\n    fn imp() -> u8 { 2 }\n    imp()\n}\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A glob in a nearer block may bring in a namesake of a local function, so
/// a call there may mean either: the outer `leaf` is no dead code.
#[test]
fn a_nearer_glob_may_call_what_a_local_function_hides() {
    let code = "pub mod other { pub fn leaf() -> u8 { 2 } }\n\
                // qual:api\npub fn run() -> u8 { fn leaf() -> u8 { 1 } let a = leaf(); { use crate::other::*; a + leaf() } }\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A method call never means a local function: `S.leaf()` beside a local
/// `fn leaf` calls the method.
#[test]
fn a_method_call_is_no_call_of_a_local_function() {
    let code = "pub struct S;\nimpl S { fn leaf(&self) -> u8 { 2 } }\n\
                // qual:api\npub fn run() -> u8 { fn leaf() -> u8 { 1 } S.leaf() + leaf() }\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
    let tested = "pub struct S;\nimpl S { pub fn leaf(&self) -> u8 { 2 } }\n\
                  fn main() { S.leaf(); }\n\
                  #[test] fn t() { fn leaf() -> u8 { 1 } assert_eq!(S.leaf(), leaf() + 1); }\n";
    assert_eq!(untested(tested), Vec::<String>::new());
}

/// A module declared in a body sees none of the body's functions: its own
/// `leaf` is the one its functions call.
#[test]
fn a_module_in_a_body_calls_its_own_functions() {
    let code = "// qual:api\npub fn run() -> u8 {\n    fn leaf() -> u8 { 1 }\n\
                mod m { pub fn leaf() -> u8 { 2 } pub fn x() -> u8 { leaf() } }\n    leaf() + m::x()\n}\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A production call through an alias does not make the original a function
/// production calls, so no TQ-003 finding asks for its test (#89 R3-17, a
/// known limit, `book/test-quality.md`).
#[test]
fn a_production_call_through_an_alias_asks_for_no_test_known_limit() {
    let code =
        "fn q() -> u8 { 1 }\nmod m { use super::q as renamed; pub fn r() -> u8 { renamed() } }\n\
                fn main() { m::r(); }\n#[test] fn unrelated() { assert!(true); }\n";
    assert_eq!(untested(code), ["m::r"]);
}
