//! End to end: which functions a test reaches through the code it calls
//! (TQ-003).

use super::analysed_as;
use crate::domain::findings::TqFindingKind;

/// The functions TQ-003 reports untested in `code`.
pub(super) fn untested(code: &str) -> Vec<String> {
    let findings = analysed_as("src/main.rs", code).findings;
    let tq = findings.test_quality.into_iter();
    tq.filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.function_name)
        .collect()
}

/// `main` calls `work`; the only test calls `page`, with `body` in it.
pub(super) fn with_page(items: &str, body: &str) -> String {
    format!(
        "fn work() -> u8 {{ 1 }}\n{items}\nfn page(v: Vec<u8>) -> u8 {{ {body} 1 }}\n\
         fn main() {{ work(); page(vec![]); }}\n\
         #[test] fn unit() {{ assert_eq!(page(vec![]), 1); }}"
    )
}

/// Items beside `page`, and the body through which it uses `work`.
const USES: &[(&str, &str)] = &[
        ("", "work();"),
        ("", "v.iter().map(work);"),
        ("", "let f: fn() -> u8 = work; f();"),
        ("", "html! { <ul>{ for v.iter().map(work) }</ul> };"),
        ("", "ext::hi!(@1 v, u8, work);"),
        ("", "ext::table!(\"a\" => work)(1);"),
        ("", "let _ = quote! { fn x() { work() } };"),
        ("use crate::work as task;", "task();"),
        ("mod m { pub use crate::work as task; }", "m::task();"),
        (
            "trait T { fn go(&self) -> u8 { work() } } impl T for u8 {}",
            "1u8.go();",
        ),
        ("const TABLE: [fn() -> u8; 1] = [work];", "TABLE[0]();"),
        (
            "static CELL: LazyLock<u8> = LazyLock::new(|| work());",
            "let _ = *CELL;",
        ),
        (
            "static CELL: LazyLock<u8> = LazyLock::new(work);",
            "m(&CELL);",
        ),
        (
            "lazy_static! { static ref CELL: u8 = work(); }",
            "let _ = *CELL;",
        ),
        (
            "thread_local! { static CELL: Cell<u8> = Cell::new(work()); }",
            "CELL.with(|c| c.get());",
        ),
        ("macro_rules! run { () => { work() }; }", "run!();"),
        (
            "macro_rules! run { () => { work() }; } macro_rules! go { ($x:expr) => { run!() }; }",
            "go!(1);",
        ),
        (
            "macro_rules! run { () => { let f: fn() -> u8 = work; f() }; }",
            "run!();",
        ),
        (
            "macro_rules! step { ($f:path, $x:expr) => { $f($x) }; }",
            "step!(work, v);",
        ),
        (
            "macro_rules! step { ($f:path => $x:expr) => { $f($x) }; }",
            "step!(work => v);",
        ),
        (
        "macro_rules! cell { ($($x:tt)*) => { struct S $($x)* ; static CELL: u8 = work(); }; } cell!();",
        "let _ = CELL;",
    ),
    (
        "use crate::work as task; macro_rules! run { () => { task() }; }",
        "run!();",
    ),
    // Declared in an input that does not read as Rust.
    (
        "thread_local! { static CELL: Cell<u8> = Cell::new(work()) }",
        "CELL.with(|c| c.get());",
    ),
    (
        "ext::statics! { static mut CELL: u8 = work() }",
        "let _ = CELL;",
    ),
    (
        "bitflags! { struct F: u8 { const A = work(); } }",
        "let _ = F::A;",
    ),
    (
        "struct S; impl S { fn go(&self) { work(); } }",
        "S.go();",
    ),
    (
        "struct A; struct B; impl A { fn go(&self) { work(); } } impl B { fn go(&self) {} }",
        "make().go();",
    ),
        (
            "struct S; impl S { const CELL: u8 = work(); }",
            "let _ = S::CELL;",
        ),
        (
            "trait T { const CELL: u8 = work(); } impl T for u8 {}",
            "let _ = u8::CELL;",
        ),
        (
            "ext::statics! { pub static mut CELL: u8 = work(); }",
            "let _ = CELL;",
        ),
        (
            "cfg_if! { if #[cfg(unix)] { fn inner() -> u8 { work() } } }",
            "inner();",
        ),
    (
        "macro_rules! go { () => { work() } } use go as run;",
        "run!();",
    ),
    (
        "macro_rules! go { () => { work() } } pub(crate) use go as run;",
        "crate::run!();",
    ),
];

#[test]
fn a_test_reaches_what_the_code_it_calls_uses() {
    for (items, body) in USES {
        let found = untested(&with_page(items, body));
        assert!(!found.contains(&"work".to_string()), "{items} {body}");
    }
}

/// The same, where `page` never runs `work`.
const SHARES_A_NAME: &[(&str, &str)] = &[
    // A trait of the workspace is called by name, or not at all.
    (
        "struct R; trait T { fn go(&self); } impl T for R { fn go(&self) { work(); } }",
        "let _ = R;",
    ),
    // Nobody handles an `R`.
    (
        "struct R; impl Drop for R { fn drop(&mut self) { work(); } }",
        "",
    ),
    (
        "macro_rules! c { ($m:expr) => { [$m] } }",
        "let work = 1; c!(work);",
    ),
    (
        "macro_rules! c { ($m:expr) => { [$m] } }",
        "let _ = stringify!(c!(work));",
    ),
    (
        "lazy_static! { static ref CELL: Cell<u8> = Cell::new(work()); }",
        "let _ = Cell::new(1);",
    ),
    ("", ""),
    ("", "let work = 1; m(work);"),
    ("", "let work = 1; let _ = ext::take!(key: work);"),
    ("", "for work in v { m(work); }"),
    ("", "v.iter().map(|work| work + 1);"),
    ("", "let _ = std::hint::work();"),
    ("", "let _ = ext::take!(key: std::hint::work);"),
    ("", "let _ = stringify!(work);"),
    ("", "let _ = stringify!(key: work);"),
    ("use crate::work as task;", "Ext::task();"),
    ("macro_rules! run { () => { work() }; }", ""),
    ("static CELL: LazyLock<u8> = LazyLock::new(work);", ""),
];

#[test]
fn a_test_does_not_reach_a_name_the_code_only_shares() {
    for (items, body) in SHARES_A_NAME {
        let found = untested(&with_page(items, body));
        assert!(found.contains(&"work".to_string()), "{items} {body}");
    }
}

/// Production calls `work` by no more than its name suggests, or a test does
/// call it.
#[test]
fn a_macro_invents_no_call_that_lacks_a_test() {
    for items in [
        // Two definitions: which one runs is not known.
        "macro_rules! go { () => { work() } } macro_rules! go { () => {} } fn main() { go!(); }",
        "mod a { macro_rules! go { () => { work() } } } macro_rules! go { () => {} } fn main() { go!(); }",
        "macro_rules! dbg { () => { work() } } fn main() { std::dbg!(); }",
        // The macro writes a test that runs what it is given.
        "macro_rules! check { ($f:ident) => { #[test] fn example() { $f(); } } } check!(work); fn main() {}",
        "macro_rules! check { ($f:ident) => { #[test] fn example() { $f(); } } } check!(work); fn main() { work(); }",
        "macro_rules! check { ($($n:ident: $e:expr,)*) => { $(#[tokio::test] fn $n() { $e; })* } } \
         check! { a: work(), } fn main() { work(); }",
        "macro_rules! check { ($f:ident) => { #[test] fn example() { $f(); } } } \
         macro_rules! all { ($f:ident) => { check!($f); } } all!(work); fn main() { work(); }",
    ] {
        let code = format!("fn work() -> u8 {{ 1 }}\n{items}");
        assert_eq!(untested(&code), Vec::<String>::new(), "{items}");
    }
}

#[test]
fn production_calls_what_a_renamed_macro_runs() {
    let code = "fn work() -> u8 { 1 }\nmacro_rules! go { () => { work() } }\nuse go as run;\nfn main() { run!(); }";
    assert_eq!(untested(code), ["work"]);
}

#[test]
fn what_only_a_build_without_tests_has_counts_as_reached_known_limit() {
    // The test does not run `work`, and that goes unreported: `cfg(not(test))`
    // is not told apart from code every build has.
    let found = untested(&with_page("", "#[cfg(not(test))] work();"));
    assert_eq!(found, Vec::<String>::new());
}
