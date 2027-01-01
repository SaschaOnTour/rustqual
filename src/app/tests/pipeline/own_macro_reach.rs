//! End to end: what a test reaches through what an own macro is given (TQ-003).

use super::analysed_as;
use super::test_reach::{untested, with_page};
use crate::adapters::analyzers::dry::usage::Usage;

/// An own macro passes on what it is given, or declares with it.
const THROUGH_AN_ARGUMENT: &[(&str, &str)] = &[
    // Items written out, to which the macro adds something.
    (
        "macro_rules! lz { (static $n:ident: $t:ty = $e:expr;) => { static $n: L<$t> = L::new(|| work($e)); } } \
         lz! { static TABLE: u8 = 1; }",
        "let _ = *TABLE;",
    ),
    (
        "macro_rules! nt { (pub struct $n:ident;) => { pub struct $n; impl Display for $n { fn fmt(&self) { work(); } } } } \
         nt! { pub struct Foo; }",
        "let _ = Foo.to_string();",
    ),
    (
        "macro_rules! mk { ($f:path) => { fn foo() { run($f) } } } use mk as make; make!(work);",
        "foo();",
    ),
    // A function may be named like a type of the standard library.
    (
        "macro_rules! ints { ($($t:tt)+) => { $(fn $t() { work(); })+ } } ints! { i8 i16 }",
        "i8();",
    ),
    (
        "use crate::work as job; macro_rules! c { ($x:expr) => { [$x] } }",
        "c!(job)[0]();",
    ),
    (
        "macro_rules! go { () => { work() } } macro_rules! call { ($x:ident) => { $x!() } }",
        "call!(go);",
    ),
    (
        "macro_rules! make { () => { macro_rules! go { () => { work() } } } }",
        "make!(); go!();",
    ),
    (
        "macro_rules! c { ($v:expr, $m:path) => { $v.map($m) } }",
        "c!(Some(1), work);",
    ),
    ("macro_rules! c { ($m:expr) => { [$m] } }", "c!(crate::work)[0]();"),
    (
        "macro_rules! c { ($k:literal => $m:path) => { reg($k, $m) } }",
        "c!(\"a\" => work);",
    ),
    (
        "macro_rules! getter { ($n:ident) => { fn $n() -> u8 { work() } } } getter!(foo);",
        "foo();",
    ),
    (
        "struct S; macro_rules! imp { ($f:path) => { impl S { fn go(&self) -> u8 { $f() } } } } imp!(work);",
        "S.go();",
    ),
    (
        "struct S; macro_rules! imp { ($n:ident, $f:ident) => { fn $n(&self) -> u8 { self.run($f) } } } \
         impl S { imp!(go, work); }",
        "S.go();",
    ),
    (
        "macro_rules! imp { ($n:ident, $f:ident) => { fn $n(&self) -> u8 { run($f) } } } \
         trait T { imp!(go, work); } impl T for u8 {}",
        "1u8.go();",
    ),
];

#[test]
fn a_test_reaches_what_an_own_macro_is_given() {
    for (items, body) in THROUGH_AN_ARGUMENT {
        let found = untested(&with_page(items, body));
        assert!(!found.contains(&"work".to_string()), "{items} {body}");
    }
}

#[test]
fn a_test_of_a_function_an_own_macro_declares_touches_production() {
    let code = "fn work() -> u8 { 1 }\nmacro_rules! getter { ($n:ident) => { fn $n() -> u8 { work() } } }\n\
                getter!(foo);\nfn main() { foo(); }\n#[test] fn unit() { assert_eq!(foo(), 1); }";
    let findings = analysed_as("src/main.rs", code).findings;
    assert!(
        findings.test_quality.is_empty(),
        "{:?}",
        findings.test_quality
    );
}

#[test]
fn the_call_graph_grows_with_the_input_of_an_item_macro_not_with_its_square() {
    let edges = |names: usize| {
        let given: String = (0..names).map(|n| format!("KEY_{n} = {n}, ")).collect();
        let code = format!(
            "macro_rules! codes {{ ($($n:ident = $v:literal),* $(,)?) => {{ $(const $n: u32 = $v;)* }} }} codes! {{ {given} }}"
        );
        let parsed = vec![(
            "src/lib.rs".to_string(),
            code.clone(),
            syn::parse_file(&code).unwrap(),
        )];
        let (no_markers, no_files) = Default::default();
        let workspace =
            crate::adapters::shared::workspace::Workspace::with_tests(&parsed, &no_files);

        let usage = Usage::of(&parsed, &no_markers, &no_markers, &workspace);
        let graph = &usage.used_functions().call_graph;
        graph.values().map(Vec::len).sum::<usize>()
    };
    assert!(edges(400) < 5 * edges(100));
}
