//! What an index adds: which field of a name is meant.

use super::reported_with;
use crate::adapters::analyzers::dry::tests::resolved::indexed::{indexed, indexed_for};

/// What is reported in `b/src/lib.rs` with the index, and without.
fn both(b: &str, a: &str) -> [Vec<(String, String)>; 2] {
    let code = indexed(&[("b/src/lib.rs", b), ("a/src/lib.rs", a)]);
    [Some(&code.index), None].map(|index| reported_with(&code.parsed, index))
}

fn names(found: &[(String, String)]) -> Vec<&str> {
    found.iter().map(|(what, _)| what.as_str()).collect()
}

/// A field `x` that is read, of another type.
const OTHER: &str = "pub struct ‹+O=O#@a› { pub ‹+x=O#x.@a›: u8 }\n\
                     pub fn ‹+get@a›(‹+o=›: ‹O=O#@a›) -> u8 { ‹get@a›(‹o=›); ‹o=›.‹x=O#x.@a› }";

/// `S` with the field `x`, and a function with `body`.
fn with_body(body: &str) -> String {
    format!(
        "pub struct ‹+S=S#@b› {{ pub ‹+x=S#x.@b›: u8 }}\n\
         pub fn ‹+run@b›(‹+s=›: ‹S=S#@b›) {{ ‹run@b›(‹s=›); {body} }}"
    )
}

#[test]
fn a_field_of_the_same_name_hides_nothing() {
    for body in [
        "",
        "‹s=›.‹x=S#x.@b› = 1;",
        "‹s=›.‹x=S#x.@b› += 1;",
        "let ‹+t=› = ‹S=S#@b› { ‹x=S#x.@b›: 1 };",
        "let ‹+t=› = vec![‹S=S#@b› { ‹x=S#x.@b›: 1 }];",
        "rsx! { p { \"{s.x()}\" } b {} }",
        "rsx! { p { \"a\" } {go(‹S=S#@b› { ‹x=S#x.@b›: 1 })} b {} }",
        "let ‹S=S#@b› { ‹x=S#x.@b›: _ } = ‹s=›;",
    ] {
        let [with, without] = both(&with_body(body), OTHER);
        assert_eq!(names(&with), ["unread S.x"], "{body}");
        assert!(with[0].1.contains("its name is in use"), "{}", with[0].1);
        assert!(without.is_empty(), "{body}: {without:?}");
    }
}

#[test]
fn without_another_one_none_is_blamed() {
    let [with, _] = both(&with_body(""), "");
    assert!(!with[0].1.contains("its name is in use"), "{}", with[0].1);
}

#[test]
fn a_read_is_seen_where_it_stands() {
    for body in [
        "‹s=›.‹x=S#x.@b›;",
        "let ‹S=S#@b› { ‹x=S#x.@b›: ‹+n=› } = ‹s=›;",
        "println!(\"{}\", ‹s=›.‹x=S#x.@b›);",
        // The index does not look into a text.
        "rsx! { p { \"{s.x}\" } b {} }",
        "rsx! { p { \"{go(s).x}\" } b {} }",
        "assert!(matches!(‹s=›, ‹S=S#@b› { ‹x=S#x.@b›: 1 }));",
        // A macro's own syntax may have patterns in it.
        "rsx! { p { \"a\" } match ‹s=› { ‹S=S#@b› { ‹x=S#x.@b› } => rsx! { b {} } } }",
        "rsx! { p { \"a\" } match ‹s=› { ‹S=S#@b› { ‹x=S#x.@b›: ‹+n=› } if ‹n=› => rsx! { b {} } } }",
        "rsx! { p { \"a\" } match ‹s=› { ‹S=S#@b› { ‹x=S#x.@b›, .. } | Z => rsx! { b {} } } }",
        "rsx! { p { \"a\" } if let Some(‹S=S#@b› { ‹x=S#x.@b›, .. }) = ‹s=› { b {} } }",
    ] {
        let [with, _] = both(&with_body(body), OTHER);
        assert!(with.is_empty(), "{body}: {with:?}");
    }
}

/// The index knows the names a macro gets, but not that it reads them.
#[test]
fn a_macro_that_declares_something_reads_what_it_gets() {
    let b =
        with_body("") + "\nmacro_rules! own { ($($t:tt)*) => {} }\nown!(‹S=S#@b› { ‹x=S#x.@b› });";
    let [with, _] = both(&b, OTHER);
    assert!(with.is_empty(), "{with:?}");
}

#[test]
fn a_test_is_told_apart() {
    let b =
        with_body("") + "#[cfg(test)] mod t { #[test] fn ‹+t@b›() { super::‹s=›.‹x=S#x.@b›; } }";
    let [with, without] = both(&b, OTHER);
    assert_eq!(names(&with), ["tests S.x"]);
    assert!(without.is_empty());
}

/// Code the index was not made for, as behind `#[cfg(windows)]`.
#[test]
fn a_pattern_in_code_that_is_switched_off_reads_too() {
    for (body, is_quiet) in [
        ("if let S { x } = s {}", true),
        ("let S { x: n, .. } = s;", true),
        ("match s { S { x } if x > 1 => {} _ => {} }", true),
        ("let S { x: _ } = s;", false),
        ("let t = S { x: 1 };", false),
        ("let x = 1; let t = S { x };", false),
        ("s.x = 1;", false),
        ("s.x += 1;", false),
        ("s.x.y = 1;", true),
    ] {
        let b = with_body("") + &format!("\n#[cfg(windows)] fn off(s: S) {{ {body} }}");
        let [with, _] = both(&b, OTHER);
        assert_eq!(with.is_empty(), is_quiet, "{body}: {with:?}");
    }
}

/// Where the index says nothing, only what can be a field keeps it quiet.
#[test]
fn an_open_place_counts_if_it_can_be_the_field() {
    for (macro_body, is_quiet) in [
        ("$s.x", true),
        ("$s.x.len()", true),
        ("$s.x()", false),
        ("let x = 1; x", false),
        ("S::x", false),
        ("println!(\"{x}\")", false),
    ] {
        let b = with_body("")
            + &format!("\nmacro_rules! m {{ ($s:expr) => {{ {{ {macro_body} }} }} }}");
        let [with, _] = both(&b, OTHER);
        assert_eq!(with.is_empty(), is_quiet, "{macro_body}: {with:?}");
    }
    let b = with_body("own!(s, x);") + "\nmacro_rules! own { ($s:expr, $f:ident) => { $s.$f } }";
    let [with, _] = both(&b, OTHER);
    assert!(with.is_empty(), "{with:?}");
}

const DERIVED: &str = "#[derive(PartialEq)] ";

/// The `==` of a derived `PartialEq` on `ty`, as the index names it.
fn comparing(ty: &str) -> String {
    format!("‹s=› ‹===impl#[{ty}][`PartialEq<Self>`]eq().@b› ‹s=›;")
}

#[test]
fn a_comparison_reads_the_fields_of_its_type() {
    let compared = with_body("let ‹+t=› = EQ").replace("EQ", &comparing("S"));
    let [with, without] = both(&(DERIVED.to_string() + &compared), OTHER);
    assert!(with.is_empty() && without.is_empty(), "{with:?}");
}

/// The comparison itself may be one of references, or of options, and then does
/// not name the type. What the index prints about the two sides does.
#[test]
fn what_is_compared_is_known_by_its_type() {
    const S: &str = "‹s=~s: &S›";
    let pick = "‹pick=pick().@b~fn pick(n: u8) -> Option<S>›(1)";
    let clone = "‹clone=›()";
    let in_tests = ["tests S.x"];
    for (body, is_quiet) in [
        (format!("{S} == {S};"), true),
        (format!("{S} != {S};"), true),
        (format!("*{S} == go();"), true),
        (format!("go() == &{S};"), true),
        ("‹a=~let a: Vec<S>›.contains(&b);".to_string(), true),
        ("a.contains(&‹b=~let b: S›);".to_string(), true),
        (format!("assert_eq!({S}, b);"), true),
        (format!("assert!({S}.eq(b), \"a\");"), true),
        (format!("{pick} == b;"), true),
        (format!("{S}.{clone} == b;"), true),
        (format!("Some({S}) == b;"), true),
        (format!("{S}.take() == b;"), true),
        (format!("c.unwrap_or(d).next() == {S}.rev().next();"), true),
        (format!("a.map(|q| {pick}) == b;"), true),
        (format!("a.map(|q| {{ go(); {pick} }}) == b;"), true),
        (
            "a.map(‹pick=pick().@b~fn pick(n: u8) -> S›) == b;".to_string(),
            true,
        ),
        (format!("{S}.map(|q| ‹n=~n: u8›) == b;"), false),
        (format!("{S}.iter().map(|q| {pick}).eq(b);"), true),
        (format!("a.dedup_by_key(|q| {pick});"), true),
        (format!("a.retain(|q| {pick});"), false),
        (format!("[{S}; 1] == b;"), true),
        (format!("vec![{S}] == b;"), true),
        (format!("std::vec![{S}] == b;"), true),
        (format!("(if c {{ {S} }} else {{ d }}) == b;"), true),
        (format!("(if c {{ d }} else {{ {S} }}) == b;"), true),
        (format!("(match c {{ 1 => {S}, _ => d }}) == b;"), true),
        ("‹S=S#@b› { ‹x=S#x.@b›: 1 } == b;".to_string(), true),
        ("‹new=impl#[S]new().@b›() == b;".to_string(), false),
        (
            "‹new=impl#[S]new().@b~fn new() -> Self›() == b;".to_string(),
            true,
        ),
        (format!("{S}.len() == 1;"), false),
        (format!("{S}.‹n=S#n.@b~n: u8› == 1;"), false),
        (
            format!("{S}.‹n=impl#[S]n().@b~fn n(&self, s: &S) -> u8›() == 1;"),
            false,
        ),
        (format!("{S} < {S};"), false),
        (format!("go({S});"), false),
    ] {
        let code = DERIVED.to_string() + &with_body(&body);
        let [with, _] = both(&code, OTHER);
        assert_eq!(with.is_empty(), is_quiet, "{body}: {with:?}");
        let in_test = format!("#[cfg(test)] mod t {{ fn t() {{ {body} }} }}");
        let code = DERIVED.to_string() + &with_body("") + &in_test;
        let [with, _] = both(&code, OTHER);
        assert_eq!(names(&with) == in_tests, is_quiet, "in a test: {body}");
    }
}

#[test]
fn and_those_of_what_it_contains() {
    let outer = "\n#[derive(PartialEq)] pub struct ‹+Out=Out#@b›(Vec<‹S=S#@b›>);\n\
                 pub fn ‹+same@b›(‹+s=›: ‹Out=Out#@b›) { ‹same@b›(‹s=›); EQ }";
    let code = DERIVED.to_string() + &with_body("") + &outer.replace("EQ", &comparing("Out"));
    assert!(both(&code, OTHER)[0].is_empty());
}

/// With a feature on, the same place compares something else.
#[test]
fn what_any_build_compares_is_compared() {
    let code = |ty: &str| {
        let pick = format!("‹pick=pick().@b~fn pick() -> {ty}›");
        let local = format!("‹s=~s: &{ty}›");
        let other = "#[derive(PartialEq)] pub struct ‹+T=T#@b› { pub ‹+z=T#z.@b›: u8 }\n\
                     pub fn ‹+make@b›() -> ‹T=T#@b› { ‹make@b›() }\n";
        [
            format!("{pick}() == {pick}();"),
            format!("{local} == {local};"),
        ]
        .map(|body| other.to_string() + DERIVED + &with_body(&body))
    };
    let [of_functions, of_locals] = [0, 1].map(|at| ["S", "T"].map(|ty| code(ty)[at].clone()));
    for [first, second] in [of_functions, of_locals] {
        for builds in [[&first, &second], [&second, &first]] {
            let files = builds.map(|code| [("b/src/lib.rs", code.as_str())]);
            let code = indexed_for(&[&files[0], &files[1]]);
            let found = reported_with(&code.parsed, Some(&code.index));
            assert!(found.is_empty(), "{found:?}");
        }
    }
}

/// Fields are not always written as rustc likes them.
#[test]
fn a_field_with_a_capital_letter_is_one_too() {
    for (ty, field) in [("S", "userId"), ("S", "Name"), ("Myimpl", "x")] {
        let b = format!(
            "pub struct ‹+{ty}={ty}#@b› {{ pub ‹+{field}={ty}#{field}.@b›: u8 }}\n\
             pub fn ‹+run@b›() -> ‹{ty}={ty}#@b› {{ ‹run@b›(); \
             ‹{ty}={ty}#@b› {{ ‹{field}={ty}#{field}.@b›: 1 }} }}"
        );
        let [with, _] = both(&b, "");
        assert_eq!(names(&with), [format!("unread {ty}.{field}")]);
    }
}

#[test]
fn and_behind_an_import_by_another_name() {
    let outer = "\nuse ‹S=S#@b› as Inner;\n\
                 #[derive(PartialEq)] pub struct ‹+Out=Out#@b›(‹Inner=S#@b›);\n\
                 pub fn ‹+same@b›(‹+s=›: ‹Out=Out#@b›) { ‹same@b›(‹s=›); EQ }";
    let code = DERIVED.to_string() + &with_body("") + &outer.replace("EQ", &comparing("Out"));
    assert!(both(&code, OTHER)[0].is_empty());
}

/// The type a compared field has may be written as an alias.
#[test]
fn and_behind_an_alias() {
    let outer = "\npub type ‹+All=All#@b› = Vec<‹S=S#@b›>;\n\
                 #[derive(PartialEq)] pub struct ‹+Out=Out#@b›(‹All=All#@b›);\n\
                 pub fn ‹+same@b›(‹+s=›: ‹Out=Out#@b›) { ‹same@b›(‹s=›); EQ }";
    let code = DERIVED.to_string() + &with_body("") + &outer.replace("EQ", &comparing("Out"));
    assert!(both(&code, OTHER)[0].is_empty());
}

/// An own macro compares what it is given if it puts an argument beside `==`.
#[test]
fn and_what_an_own_macro_compares() {
    const S: &str = "‹s=~s: &S›";
    for (definition, is_quiet) in [
        ("($a:expr, $b:expr) => { $a != $b }", true),
        ("($a:expr, $b:expr) => { if *$a == *$b { go() } }", true),
        ("($a:expr, $b:expr) => { assert_eq!($a, $b) }", true),
        ("($a:expr, $b:expr) => { if 1 == 2 { go($a, $b) } }", false),
        ("($a:expr, $b:expr) => { go($a, $b) }", false),
    ] {
        let code = DERIVED.to_string() + &with_body(&format!("own!({S}, b);"));
        let code = code + &format!("\nmacro_rules! own {{ {definition} }}");
        let [with, _] = both(&code, OTHER);
        assert_eq!(with.is_empty(), is_quiet, "{definition}: {with:?}");
    }
}

#[test]
fn without_one_the_field_is_reported_with_a_hint() {
    let [with, without] = both(&(DERIVED.to_string() + &with_body("")), OTHER);
    assert_eq!(names(&with), ["unread S.x"], "{without:?}");
    assert!(with[0].1.contains("compare"), "{}", with[0].1);
    assert!(without.is_empty());
    let in_a_test = format!(
        "#[cfg(test)] mod t {{ #[test] fn ‹+t@b›() {{ {} }} }}",
        comparing("S")
    );
    let [with, _] = both(&(DERIVED.to_string() + &with_body("") + &in_a_test), OTHER);
    assert_eq!(names(&with), ["tests S.x"]);
}

/// A type in test code is there for its tests, which compare its values.
#[test]
fn a_derived_partial_eq_reads_the_fields_of_test_code() {
    // Tests compare through `prop_assert_eq!`, `assert_matches!` and generic
    // helpers the syntax does not see, so in test code the derive reads, as it
    // does for rustc.
    let compared = "assert_eq!(‹e=~e: &E›, ‹e=~e: &E›);";
    let by_a_helper = "go(‹e=~e: &E›);";
    let by_a_foreign_macro = "prop_assert_eq!(‹e=~e: &E›, ‹e=~e: &E›);";
    let read = "go(‹e=~e: &E›.‹y=t/E#y.@b›);";
    for body in [compared, by_a_helper, by_a_foreign_macro, read] {
        let code = format!(
            "#[cfg(test)] mod t {{\n\
             #[derive(PartialEq)] pub struct ‹+E=t/E#@b› {{ pub ‹+y=t/E#y.@b›: u8 }}\n\
             #[test] fn ‹+t@b›(‹+e=~e: &E›: &E) {{ {body} }} }}"
        );
        assert_eq!(both(&code, OTHER), [vec![], vec![]], "{body}");
    }
}
