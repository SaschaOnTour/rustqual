//! What counts as reading a field, and what does not.

use super::reported;

/// `struct S { x: u8 }` and a function with `body`, which gets `s: S`.
fn reads(body: &str) -> bool {
    let code = format!(
        "#[derive(Default)] pub struct S {{ pub x: u8, pub y: u8 }}\n\
         macro_rules! own {{ ($($t:tt)*) => {{}} }}\n\
         macro_rules! take {{ ($s:expr, $p:pat, $e:expr) => {{ if let $p = $s {{ $e }} }} }}\n\
         pub fn run(mut s: S) {{ s.y; {body} }}"
    );
    let found = reported(&code);
    assert!(
        found.is_empty() || found == ["unread S.x"],
        "{body}: {found:?}"
    );
    found.is_empty()
}

const READING: &[&str] = &[
    "let a = s.x;",
    "let a = &mut s.x;",
    "s.x.push(1);",
    "(s.x)(1);",
    "if s.x > 1 {}",
    "*s.x = 1;",
    "s.x[0] = 1;",
    "s.x.z = 1;",
    "s.y = s.x;",
    "s.y += s.x;",
    "let S { x, .. } = s;",
    "let S { x: a, .. } = s;",
    "match s { S { x: 1, .. } => {} _ => {} }",
    "let f = |S { x, .. }: S| 1;",
    "println!(\"{}\", s.x);",
    "assert!(matches!(s, S { x: 1, .. }));",
    "select! { a = s.x => {} }",
    "foreign! { div { \"{s.x}\" } }",
    "foreign! { div { {s.x.len()} } }",
    "foreign! { let S { x, .. } = s; one two }",
    "own!(s, x);",
    "own!(s => x);",
    "own!(s; x);",
    "own!(s, [x]);",
    "own!(s = x);",
    "own!(get x from s);",
    "foreign! { one two s.x three }",
    "foreign! { one (a b s.x) }",
    "foreign! { for S { x, .. } in list { p } one two }",
    "foreign! { for S { x: n, .. } in list { p } one two }",
    "let (n, m); S { x: n, y: m } = s;",
    "let n; (S { x: n, .. }, _) = (s, 1);",
    "let n; Some(S { x: n, .. }) = Some(s);",
    "let_else!(S { x, y: _ } = s);",
    "let n; [S { x: n, .. }] = [s];",
    "take!(s, S { x: n, .. }, n);",
    "take!(s, S { x, y: m }, x + m);",
    "offset_of!(S, x);",
];

const ONLY_FILLING: &[&str] = &[
    "",
    "s.x = 1;",
    "(s.x) = 1;",
    "s.x += 1;",
    "let t = S { x: 1, y: 2 };",
    "let x = 1; let t = S { x, y: 2 };",
    "let t = S { y: 1, ..s };",
    "let S { x: _, y } = s;",
    "let S { y, .. } = s;",
    "let m; S { x: _, y: m } = s;",
    "(s.x, s.y) = (1, 2);",
    "[s.x] = [1];",
    "s.x();",
    "let x = 1; println!(\"{x}\");",
    "let t = vec![S { x: 1, y: 2 }];",
    "println!(\"s.x {}\", 1);",
    "foreign! { Comp { x: 1 } one two }",
    "let x = 1; println!(\"{}\", x);",
    "let x = 1; assert_eq!(x, 1);",
    "println!(\"{:.x$}\", 1);",
    "own!(S { x: 1, y: 2 });",
    "foreign! { row (x, y) one two }",
    "foreign! { one two; a 0..x }",
    "foreign! { s.x() one two }",
    "foreign! { div { \"{s.x()}\" } }",
    "foreign! { if s == S { x: 1 } || b { p } one two }",
    "foreign! { if S { x: 1 } == s { p {} } one two }",
    "foreign! { if S { y: x::y() } = s {} one two }",
];

#[test]
fn what_looks_at_the_value_reads_it_and_what_fills_it_does_not() {
    for (bodies, expected) in [(READING, true), (ONLY_FILLING, false)] {
        for body in bodies {
            assert_eq!(reads(body), expected, "{body}");
        }
    }
}

#[test]
fn a_field_of_a_variant_is_one_too() {
    let code = |pattern: &str| {
        format!(
            "pub enum E {{ A {{ x: u8 }}, B }}\n\
             pub fn run(e: E) {{ let a = E::A {{ x: 1 }}; match e {{ {pattern} => {{}} _ => {{}} }} }}"
        )
    };
    assert_eq!(reported(&code("E::A { .. }")), ["unread E::A.x"]);
    assert!(reported(&code("E::A { x }")).is_empty());
}

#[test]
fn a_test_alone_is_named_as_such() {
    let code = "pub struct S { pub x: u8 } pub fn run() -> S { S { x: 1 } }\n\
                #[cfg(test)] mod tests { #[test] fn t() { assert_eq!(super::run().x, 1); } }";
    assert_eq!(reported(code), ["tests S.x"]);
}

#[test]
fn an_example_in_the_docs_is_a_test() {
    let code =
        "/// ```\n/// assert_eq!(lib::run().x, 1);\n/// ```\npub fn run() -> S { S { x: 1 } }\n\
                pub struct S { pub x: u8 }";
    assert_eq!(reported(code), ["tests S.x"]);
}

#[test]
fn it_is_reported_where_it_stands() {
    let code = "pub struct S {\n    /// What.\n    pub x: u8,\n}\npub fn run() -> S { S { x: 1 } }";
    let file = syn::parse_file(code).expect("parse");
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), file)];
    let none = Default::default();
    let tests = Default::default();
    let workspace = crate::adapters::shared::workspace::Workspace::with_tests(&parsed, &tests);

    let usage =
        crate::adapters::analyzers::dry::usage::Usage::of(&parsed, &none, &none, &workspace);
    let found = super::detect_unread_fields(&usage, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].file.as_str(), found[0].line), ("src/lib.rs", 3));
}

#[test]
fn a_raw_name_is_the_same_name() {
    let code = |body: &str| {
        format!(
            "pub struct S {{ r#type: u8 }}\n\
             pub fn run() {{ let mut s = S {{ r#type: 1 }}; {body} }}"
        )
    };
    assert_eq!(reported(&code("")), ["unread S.r#type"]);
    assert!(reported(&code("s.r#type;")).is_empty());
}

/// `impl_sum!(S { x, y });` stands where no value can: the macro declares
/// something, and gets the fields for that.
#[test]
fn a_macro_that_declares_something_reads_the_fields_it_is_given() {
    for (item, is_quiet) in [
        ("own!(S { x, y });", true),
        ("own!(S { x: u8 });", true),
        ("own!(S: x, y);", true),
        ("own!(S; x, y);", true),
        ("impl S { own!(x, y); }", true),
        ("ext::implement_vertex!(S, x, y);", true),
        ("ext::row!(S { x, y });", true),
        ("ext::table! { S { x, y } T }", true),
        ("thread_local! { static A: S = S { x: 1, y: 2 }; }", false),
        ("fn f() { own!(S { x: 1, y: 2 }); }", false),
        ("fn f() { let (x, y) = (1, 2); own!(S { x, y }); }", false),
        ("macro_rules! x { ($x:ident) => { S { x: 1, y } } }", false),
        ("ext::other!(S, y);", false),
    ] {
        let code = format!(
            "pub struct S {{ pub x: u8, pub y: u8 }}\n\
             macro_rules! own {{ ($($t:tt)*) => {{}} }}\n\
             pub fn run(s: S) {{ s.y; }}\n{item}"
        );
        assert_eq!(reported(&code).is_empty(), is_quiet, "{item}");
    }
}
