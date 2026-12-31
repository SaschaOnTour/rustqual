//! End to end: which tests touch production code (TQ-002).

use super::{analysed_as, analysed_files};
use crate::domain::findings::TqFindingKind;

/// The names of the tests reported for touching nothing, for a program whose
/// `work` is used and whose tests are `tests`.
fn without_sut(tests: &str) -> Vec<String> {
    let code = format!(
        "fn work() -> u8 {{ 1 }}\nfn Wrap() {{}}\nenum Kind {{ A(u8), B, C {{ c: u8 }} }}\nstruct Pair {{ a: u8 }}\nstruct Meters(u8);\nstruct Unit;\n\
         fn main() {{ work(); Wrap(); Kind::B; Pair {{ a: 1 }}; Meters(1); Unit; }}\n{tests}"
    );
    let analysis = analysed_as("src/main.rs", &code);
    let found = analysis.findings.test_quality.into_iter();
    found
        .filter(|f| f.kind == TqFindingKind::NoSut)
        .map(|f| f.function_name)
        .collect()
}

/// Bodies that run `work`, or handle a type of the program.
const TOUCHES: &[&str] = &[
    "assert_eq!(work(), 1);",
    "let f: fn() -> u8 = crate::work; assert_eq!(f(), 1);",
    "for f in [work] { assert_eq!(f(), 1); }",
    "for f in vec![work] { assert_eq!(f(), 1); }",
    "assert_eq!(apply(work), 1);",
    // A local of the same name, but not there yet, not there any more, or of
    // another scope.
    "let f = work; assert_eq!(f(), 1); let work = 1; assert_eq!(work, 1);",
    "{ let work = 2; } let f = work; assert_eq!(f(), 1);",
    "let g = |work: u8| work; let f = work; assert_eq!(f(), 1);",
    "for work in [work] { assert_eq!(work(), 1); }",
    "let work: fn() -> u8 = work; assert_eq!(work(), 1);",
    // Through an alias, or a macro's own syntax.
    "use crate::work as task; let f = task; assert_eq!(f(), 1);",
    "use crate::work as task; assert_eq!(task(), 1);",
    "use crate::work as first; use first as second; assert_eq!(second(), 1);",
    "let f = ext::map! { \"a\" => work }; assert_eq!(f(), 1);",
    "macro_rules! check { ($p:expr) => { let f = $p; assert_eq!(f(), 1) } } check!(work);",
    "macro_rules! check { ($($p:expr),*) => { for f in [$($p),*] { f(); } } } check!(work);",
    "macro_rules! check { ($f:ident) => { $f::<u8>() } } check!(work);",
    "let v = rsx! { div { Wrap {} } }; assert!(v);",
    // Types.
    "assert!(matches!(next(), Kind::A(_)));",
    "let Kind::A(n) = next() else { panic!() }; assert_eq!(n, 1);",
    "let Pair { a } = next(); assert_eq!(a, 1);",
    "assert_eq!(next(), Kind::B);",
    "assert_eq!(next(), Kind::C { c: 1 });",
    "let Kind::C { c } = next() else { panic!() }; assert_eq!(c, 1);",
    "assert_eq!(next(), Pair { a: 1 });",
    "use crate::Pair as P; assert_eq!(next(), P { a: 1 });",
    "use crate::Pair as P; let p: P = next(); assert_eq!(p.a, 1);",
    "use crate::Kind as K; assert_eq!(next(), K::B);",
    "use crate::Kind::B; assert_eq!(next(), B);",
    "use crate::Kind::B as Other; assert_eq!(next(), Other);",
    "use crate::Kind::*; assert_eq!(next(), C { c: 1 });",
    "assert_eq!(format!(\"{}\", Meters(1)), \"1 m\");",
    "let Meters(n) = next(); assert_eq!(n, 1);",
    "assert_eq!(Unit.to_string(), \"unit\");",
    "const C: Pair = Pair { a: 1 }; assert_eq!(C.a, 1);",
    "let pair: Pair = read(\"a = 1\"); assert_eq!(pair.a, 1);",
    "assert!(\"1\".parse::<Meters>().is_ok());",
    "let all = read::<Vec<Pair>>(\"[]\"); assert!(all.is_empty());",
    "assert!(<Kind as Default>::default().is_ok());",
    // Quoted code, unlike the text of `stringify!`: a test hands it to a runner.
    "run(quote! { assert_eq!(Pair::default().a, 0); });",
    "let e: syn::Expr = syn::parse_quote!(Pair::default()); assert!(eval(e));",
    "run(quote! { let p: Pair = Default::default(); });",
    "run(quote! { match x { Pair::A => 1 } });",
    // A helper the test declares and calls counts as a helper beside it does,
    // whatever it uses (#89 R3-13: such a call is recorded by its own key).
    "fn check(x: u8) { assert_eq!(x, 1); } check(1);",
    "fn compute<T: Copy>(x: T) -> T { x } assert_eq!(compute(1), 1);",
];

#[test]
fn a_test_that_uses_production_code_is_not_reported() {
    for body in TOUCHES {
        let found = without_sut(&format!("#[test] fn unit() {{ {body} }}"));
        assert_eq!(found, Vec::<String>::new(), "{body}");
    }
}

/// Bodies that merely spell `work`, or bind it themselves.
const TOUCHES_NOTHING: &[&str] = &[
    "assert!(true);",
    "let work = 1; assert_eq!(work, 1);",
    "for work in [1] { assert_eq!(work, 1); }",
    "let work = || 1; assert_eq!(work(), 1);",
    "let work = || 1; let y = work(); assert_eq!(y, 1);",
    "assert_eq!(stringify!(work), \"work\");",
    "assert_eq!(stringify!(Unit), \"Unit\");",
    "assert!(!cfg!(work));",
    "let _ = ext::m!(1 => Result::<std::fmt::Wrap, u8>::Err(0)); assert!(true);",
    "assert!(matches!(1, work));",
    "assert_eq!(format!(\"{work}\", work = 1), \"1\");",
    "use crate::work as task; assert!(true);",
    "use crate::work as task; assert!(Ext::task());",
    "assert_eq!(next(), Some(1));",
    "use crate::Kind::B; assert!(true);",
    // Not a component, or no tag: a type, a comparison, a quotation.
    "let v: Option<Wrap> = None; assert!(v.is_none());",
    "assert_eq!(stringify!(x as Wrap), \"x as Wrap\");",
    "let Wrap = 2; assert!(ext::take!(key: 1 < Wrap));",
    "let Wrap = 2; assert!(ext::take!(key: 1 << Wrap));",
    "let v = html! { <p>{ stringify!(<Wrap />) }</p> }; assert!(v);",
    // Of the standard library, whatever the program calls its own.
    "assert_eq!(std::hint::work(1), 1);",
    "let e = std::fmt::Unit; assert!(true);",
    "let r = std::ops::Pair { a: 1 }; assert!(true);",
    "let n: std::num::Meters = next(); assert_eq!(n, 1);",
];

#[test]
fn a_test_that_only_spells_a_name_is_reported() {
    for body in TOUCHES_NOTHING {
        let found = without_sut(&format!("#[test] fn unit() {{ {body} }}"));
        assert_eq!(found, ["unit"], "{body}");
    }
}

#[test]
fn each_test_answers_for_itself() {
    let found = without_sut(
        "#[test] fn first() { assert_eq!(work(), 1); }\n\
         #[test] fn second() { assert!(true); }\n\
         #[test] fn outer() { let f = work; #[test] fn inner() { assert!(true); } assert_eq!(f(), 1); }",
    );
    assert_eq!(found, ["second", "inner"]);
    let found = without_sut(
        "#[test] fn outer() { #[test] fn inner() { assert_eq!(work(), 1); } assert!(true); }",
    );
    assert_eq!(found, ["outer"]);
}

#[test]
fn an_alias_from_outside_the_test_counts() {
    let found = without_sut(
        "#[cfg(test)] mod t { use crate::work as task; #[test] fn unit() { assert_eq!(task(), 1); } }",
    );
    assert_eq!(found, Vec::<String>::new());
}

/// Whole programs whose test `unit` runs production code.
const REACHES_PRODUCTION: &[&str] = &[
    // Methods, which only their name identifies.
    "trait T { fn go(&self); } fn main() { x().go(); } #[test] fn unit() { next().go(); }",
    "struct P; impl P { fn make() -> u8 { 1 } } type Short = P; fn main() { Short::make(); } \
     #[test] fn unit() { assert_eq!(Short::make(), 1); }",
    // An alias production code declares.
    "mod engine { pub fn work() -> u8 { 1 } } use engine::work as task; fn main() { task(); } \
     #[test] fn unit() { assert_eq!(task(), 1); }",
    // Aliases that lead back to each other.
    "mod a { pub fn run() {} } mod x { pub use crate::a::run as go; } \
     mod y { pub use crate::x::go as run; } fn main() { y::run(); } \
     #[test] fn unit() { assert_eq!(y::run(), ()); }",
];

#[test]
fn a_test_reaches_methods_and_aliases_of_production() {
    for code in REACHES_PRODUCTION {
        let found = analysed_as("src/main.rs", code).findings.test_quality;
        let without_sut = found.iter().any(|f| f.kind == TqFindingKind::NoSut);
        assert!(!without_sut, "{code}");
    }
}

#[test]
fn an_import_a_macro_writes_counts_wherever_the_macro_is_defined() {
    let import = "macro_rules! imp { () => { use crate::work as task; }; }";
    let test = "imp!(); #[test] fn unit() { assert_eq!(task(), 1); }";
    for tests in [
        format!("{import} #[cfg(test)] mod t {{ {test} }}"),
        format!("#[cfg(test)] mod t {{ {import} {test} }}"),
    ] {
        assert_eq!(without_sut(&tests), Vec::<String>::new(), "{tests}");
    }
}

#[test]
fn a_function_a_macro_writes_for_production_is_contact() {
    for items in [
        "macro_rules! getter { ($n:ident) => { fn $n() -> u8 { 7 } } } getter!(foo);",
        "macro_rules! getter { () => { fn foo() -> u8 { 7 } } } getter!();",
        "macro_rules! cfg_rt { ($($i:item)*) => { $($i)* } } cfg_rt! { pub fn foo() -> u8 { 7 } }",
        "macro_rules! both { ($n:ident) => { fn $n() -> u8 { 7 } #[test] fn t() { $n(); } } } both!(foo);",
    ] {
        let test = format!("{items} #[test] fn unit() {{ assert_eq!(foo(), 7); }}");
        assert_eq!(without_sut(&test), Vec::<String>::new(), "{items}");
    }
    // A helper only the tests have.
    let test = "#[cfg(test)] mod t { macro_rules! getter { ($n:ident) => { fn $n() -> u8 { 7 } } } getter!(foo); \
                #[test] fn unit() { assert_eq!(foo(), 7); } }";
    assert_eq!(without_sut(test), ["t::unit"]);
}

#[test]
fn a_quoted_test_is_none() {
    let found = without_sut("fn gen() { quote! { #[test] fn unit() { assert!(true); } }; }");
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn the_finding_names_the_file_and_line_of_the_test() {
    let analysis = analysed_files(&[
        ("src/lib.rs", "pub fn work() {}"),
        ("tests/it.rs", "#[test]\nfn unit() { assert!(true); }"),
    ]);
    let found = analysis.findings.test_quality.iter();
    let places: Vec<_> = found
        .filter(|f| f.kind == TqFindingKind::NoSut)
        .map(|f| (f.common.file.as_str(), f.common.line))
        .collect();
    assert_eq!(places, [("tests/it.rs", 2)]);
}
