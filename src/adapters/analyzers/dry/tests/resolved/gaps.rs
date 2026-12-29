use super::{indexed, verdict, verdict_on, Verdict};

const LEN: &str = "pub fn ‹+len@b›() {}";

#[test]
fn a_place_the_index_does_not_explain_leaves_it_open() {
    for (what, a) in [
        ("a macro body", "macro_rules! m { () => { b::len() } }"),
        (
            "a path in a string",
            "#[schemars(schema_with = \"b::len\")] struct ‹+S=S#@a›;",
        ),
        ("an expression in a string", "#[derive(B)] struct ‹+S=S#@a› { #[builder(default = \"b::len() + 1\")] ‹+n=S#n.@a›: u8 }"),
        (
            "a type in a string",
            "#[schemars(with = \"Option<b::len>\")] struct ‹+S=S#@a›;",
        ),
        (
            "code that is not built",
            "#[cfg(windows)] fn run() { b::len() }",
        ),
        (
            "a declaration that is missing",
            "pub fn ‹+run@a›() { ‹len=other/len().@b›() }",
        ),
    ] {
        assert_eq!(verdict("len", LEN, a), Verdict::Unclear, "{what}");
    }
}

#[test]
fn an_example_is_a_test() {
    for (what, a) in [
        (
            "an example in the docs of the crate",
            "//! ```\n//! b::len();\n//! ```\npub fn ‹+run@a›() {}",
        ),
        (
            "an example in a block comment",
            "/** Text.\n```\nb::len();\n``` */\npub fn ‹+run@a›() {}",
        ),
        (
            "an example between tildes",
            "/// ~~~\n/// b::len();\n/// ~~~\npub fn ‹+run@a›() {}",
        ),
        (
            "an example after a broken one",
            "/// ```\npub fn ‹+x@a›() {}\n/// ```\n/// b::len();\n/// ```\npub fn ‹+run@a›() {}",
        ),
        (
            "a doc example",
            "/// ```\n/// b::len();\n/// ```\npub fn ‹+run@a›() {}",
        ),
    ] {
        assert_eq!(verdict("len", LEN, a), Verdict::Tests, "{what}");
    }
}

#[test]
fn a_word_in_a_text_is_no_open_place() {
    for a in [
        "fn ‹+run@a›() { println!(\"the len of it\") }",
        "fn ‹+run@a›() { println!(\"{{len}}\") }",
        "/// The len of it.\npub fn ‹+run@a›() {}",
        "/* len() */",
        "/// See [`b::len`].\npub fn ‹+run@a›() {}",
        "pub const ‹+KEY=KEY.@a›: &str = \"len\";",
        "fn ‹+run@a›() { println!(\"{}\", \"b::len\") }",
    ] {
        assert_eq!(verdict("len", LEN, a), Verdict::Nobody, "{a}");
    }
}

#[test]
fn a_doc_link_uses_nothing() {
    let link = "/// See [`b::T`].\npub fn ‹+run@a›() {}";
    assert_eq!(verdict("T", "pub struct ‹+T=T#@b›;", link), Verdict::Nobody);
}

#[test]
fn a_file_the_index_does_not_know_leaves_it_open() {
    let code = indexed(&[("b/src/lib.rs", LEN)]);
    let code = code.and_unknown("c/src/lib.rs", "fn run() { b::len() }");
    assert_eq!(verdict_on(&code, "len"), Verdict::Unclear);
    let not_declared = verdict("len", "pub fn len() {}", "");
    assert_eq!(not_declared, Verdict::Unclear);
}

#[test]
fn a_function_a_macro_gets_to_see_stays_open() {
    for (code, expected) in [
        ("#[tool] pub fn ‹+len@b›() {}", Verdict::Unclear),
        (
            "#[axum::debug_handler] pub fn ‹+len@b›() {}",
            Verdict::Unclear,
        ),
        (
            "#[tool_router] impl ‹T=T#@b› { pub fn ‹+len@b›() {} }",
            Verdict::Unclear,
        ),
        (
            "impl ‹T=T#@b› { #[tool] pub fn ‹+len@b›() {} }",
            Verdict::Unclear,
        ),
        ("#[inline] #[tool] pub fn ‹+len@b›() {}", Verdict::Unclear),
        ("#[tool] mod m { pub fn ‹+len@b›() {} }", Verdict::Unclear),
        (
            "#[cfg_attr(feature = \"x\", tool)] pub fn ‹+len@b›() {}",
            Verdict::Unclear,
        ),
        (
            "#[inline] #[must_use] pub fn ‹+len@b›() {}",
            Verdict::Nobody,
        ),
        (
            "/// A doc.\n#[rustfmt::skip] pub fn ‹+len@b›() {}",
            Verdict::Nobody,
        ),
        (
            "#[tool] pub fn ‹+other@b›() {}\npub fn ‹+len@b›() {}",
            Verdict::Nobody,
        ),
    ] {
        assert_eq!(verdict("len", code, ""), expected, "{code}");
    }
}

#[test]
fn write_calls_a_method_nobody_names() {
    let to =
        "pub struct ‹+S=S#@b›; impl ‹S=S#@b› { pub fn ‹+write_fmt=S#write_fmt().@b›(&self) {} }";
    let a = "pub fn ‹+run@a›() { write!(b::‹S=S#@b›, \"x\"); }";
    assert_eq!(verdict("write_fmt", to, a), Verdict::Unclear);
}

#[test]
fn an_open_place_outranks_a_use_in_tests() {
    let tested =
        format!("{LEN} #[cfg(test)] mod t {{ #[test] fn ‹+t@b›() {{ super::‹len@b›() }} }}");
    let in_a_macro = "macro_rules! m { () => { b::len() } }";
    assert_eq!(verdict("len", &tested, in_a_macro), Verdict::Unclear);
    assert_eq!(verdict("len", &tested, ""), Verdict::Tests);
}

#[test]
fn serde_names_the_functions_of_a_module() {
    let module = "pub fn ‹+serialize@b›() {}";
    let field = "#[derive(Serialize)] struct ‹+S=S#@a› { #[serde(with = \"b\")] ‹+n=S#n.@a›: u8 }";
    assert_eq!(verdict("serialize", module, field), Verdict::Unclear);
    assert_eq!(verdict("serialize", module, ""), Verdict::Nobody);
}

/// Where each name stands tells two declarations on one line apart: a use of
/// the second is none of the first.
#[test]
fn two_declarations_of_one_name_in_one_line_are_told_apart() {
    let twins = "pub fn ‹+len@b›() {} pub mod m { pub fn ‹+len=m/len().@b›() {} }";
    assert_eq!(verdict("len", twins, ""), Verdict::Nobody);
    let of_the_second = "pub fn ‹+run@a›() { b::m::‹len=m/len().@b›() }";
    assert_eq!(verdict("len", twins, of_the_second), Verdict::Nobody);
    let of_the_first = "pub fn ‹+run@a›() { b::‹len@b›() }";
    assert_eq!(verdict("len", twins, of_the_first), Verdict::Production);
}
