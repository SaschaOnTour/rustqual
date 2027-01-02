//! Code no one sees in test code: what a macro of another crate writes
//! without being handed a name (`test_suite!()`), or what `include!` puts in
//! place, may use any declaration of the file's test code.

use super::*;

/// What is reported uncalled of `code` at `path`, beside a library root that
/// makes `tests/` a folder of test targets.
fn uncalled_in(path: &str, code: &str) -> Vec<String> {
    let parse = |path: &str, code: &str| {
        let file = syn::parse_file(code).expect("parse failed");
        (path.to_string(), code.to_string(), file)
    };
    let mut files = vec![parse(path, code)];
    if path != "src/lib.rs" {
        files.push(parse("src/lib.rs", ""));
    }
    let found = dead_code_warnings(&files);
    let names = names_of_kind(&found, DeadCodeKind::Uncalled);
    names.into_iter().map(str::to_string).collect()
}

#[test]
fn a_test_function_of_a_file_a_macro_writes_unseen_code_into_may_be_used() {
    let writers = [
        "suite::test_parser!();",
        "suite::cases!(\"cases.yaml\");",
        "include!(concat!(env!(\"OUT_DIR\"), \"/cases.rs\"));",
        "include!(\"cases.in\");",
        "mod inner { suite::test_parser!(); }",
    ];
    for writer in writers {
        let in_a_test = format!("fn helper() {{}}\n{writer}");
        assert_eq!(
            uncalled_in("tests/it.rs", &in_a_test),
            Vec::<String>::new(),
            "{writer}"
        );
        let in_a_test_module =
            format!("pub fn run() {{}}\n#[cfg(test)] mod t {{ fn helper() {{}}\n{writer} }}");
        let found = uncalled_in("src/lib.rs", &in_a_test_module);
        assert_eq!(found, ["run"], "{writer}");
    }
}

#[test]
fn production_code_beside_such_a_macro_is_judged() {
    // `doc_comment::doctest!("README.md")` or generated tables in `lib.rs`
    // call nothing of the file: production is judged as without them.
    for writer in [
        "doc_comment::doctest!(\"../README.md\");",
        "include!(concat!(env!(\"OUT_DIR\"), \"/tables.rs\"));",
        "#[cfg(test)] mod t { suite::test_parser!(); }",
    ] {
        let code = format!("pub fn helper() {{}}\n{writer}");
        assert_eq!(uncalled_in("src/lib.rs", &code), ["helper"], "{writer}");
    }
}

#[test]
fn a_macro_handed_names_or_one_of_the_workspace_writes_nothing_unseen() {
    let writers = [
        "suite::cases!(other);",
        "macro_rules! cases { () => {} }\ncases!();",
        "fn other() { suite::cases!(); }",
    ];
    for writer in writers {
        let code = format!("fn helper() {{}}\n{writer}");
        let found = uncalled_in("tests/it.rs", &code);
        assert!(found.contains(&"helper".to_string()), "{writer}: {found:?}");
    }
}

#[test]
fn a_declaration_beside_such_a_macro_vouches_for_no_namesake() {
    // The test code's own declarations are not judged, a method included;
    // one named like a production function (`Logger::flush`) is no use of it.
    let parse = |path: &str, code: &str| {
        let file = syn::parse_file(code).expect("parse failed");
        (path.to_string(), code.to_string(), file)
    };
    let files = [
        parse("src/lib.rs", "pub fn flush() {}"),
        parse(
            "tests/it.rs",
            "struct L;\nimpl Logger for L { fn flush() {} }\nimpl L { fn drain(&self) {} }\nsuite::timestamp!(\"{=u32}\", 0);",
        ),
    ];
    let found = dead_code_warnings(&files);
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["flush"]);
}

/// What is reported uncalled among `files`, a library root first.
fn uncalled_among(files: &[(&str, &str)]) -> Vec<String> {
    let parsed: Vec<_> = files
        .iter()
        .map(|(path, code)| {
            let file = syn::parse_file(code).expect("parse failed");
            (path.to_string(), code.to_string(), file)
        })
        .collect();
    let found = dead_code_warnings(&parsed);
    let names = names_of_kind(&found, DeadCodeKind::Uncalled);
    names.into_iter().map(str::to_string).collect()
}

/// `include!` under another name: a `use … as`, a chain of them, a
/// re-export named by a path, a macro of the workspace that writes one, also
/// through another (the pooled namesakes: `INCLUDE_NAMES_POOL`).
/// (case, files, what is uncalled)
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const INCLUDES_BY_NAME: &[Case] = &[
    (
        "a_macro_through_a_macro",
        &[("src/lib.rs", "macro_rules! inc { ($f:literal) => { include!($f) } }\nmacro_rules! outer { ($f:literal) => { inc!($f) } }\n#[cfg(test)] mod tests { fn helper() {} #[test] fn run() { outer!(\"a.inc\"); } }")],
        &[],
    ),
    (
        "glob_from_the_parent",
        &[("src/lib.rs", "#[cfg(test)] use std::include as load;\n#[cfg(test)] mod tests { use super::*; fn helper() {} #[test] fn run() { load!(\"a.inc\"); } }")],
        &[],
    ),
    (
        "chain",
        &[("src/lib.rs", "#[cfg(test)] mod t { use std::include as load; use load as invoke; fn helper() {} #[test] fn run() { invoke!(\"a.inc\"); } }")],
        &[],
    ),
    (
        "re_export",
        &[
            ("src/lib.rs", "#[cfg(test)] pub use std::include as load;\n#[cfg(test)] mod t;"),
            ("src/t.rs", "fn helper() {}\n#[test] fn run() { crate::load!(\"a.inc\"); }"),
        ],
        &[],
    ),
    (
        "in_a_block",
        &[("src/lib.rs", "#[cfg(test)] mod t { fn helper() {} #[test] fn run() { use std::include as load; load!(\"a.inc\"); } }")],
        &[],
    ),
    (
        "own_macro_writing_one",
        &[("src/lib.rs", "#[cfg(test)] mod t { macro_rules! inc { ($f:literal) => { include!($f) }; } fn helper() {} #[test] fn run() { inc!(\"a.inc\"); } }")],
        &[],
    ),
    (
        "qualified_in_an_assertion",
        &[("src/lib.rs", "#[cfg(test)] mod t { fn helper() -> u8 { 1 } #[test] fn run() { assert_eq!(std::include!(\"a.inc\"), 1); } }")],
        &[],
    ),
    (
        "through_core_in_an_assertion",
        &[("src/lib.rs", "#[cfg(test)] mod t { fn helper() -> u8 { 1 } #[test] fn run() { assert_eq!(core::include!(\"a.inc\"), 1); } }")],
        &[],
    ),
    (
        "own_macro_forwarding_the_group",
        &[("src/lib.rs", "#[cfg(test)] mod t { macro_rules! inc { ($args:tt) => { include! $args }; } fn helper() {} #[test] fn run() { inc!((\"a.inc\")); } }")],
        &[],
    ),
    (
        "a_comparison_is_no_invocation",
        &[("src/lib.rs", "#[cfg(test)] mod t { macro_rules! nonzero { ($v:expr) => { { let include = $v; include != 0 } }; } fn helper() {} #[test] fn run() { assert!(nonzero!(1)); } }")],
        &["helper"],
    ),
];

#[test]
fn include_goes_by_the_names_it_has() {
    for (case, files, expected) in INCLUDES_BY_NAME {
        assert_eq!(uncalled_among(files), *expected, "{case}");
    }
}

/// A name a `use` gives `include!` anywhere is one everywhere: a macro of
/// that name elsewhere, or one that shadows it, or a `use` of a function
/// named `include`, keeps the file's test code from being judged (a missed
/// finding; which macro a name means is a resolver's question).
const INCLUDE_NAMES_POOL: &[Case] = &[
    (
        "use_of_another_module",
        &[("src/lib.rs", "#[cfg(test)] mod other { use std::include as check; }\n#[cfg(test)] mod tests { macro_rules! check { () => { () }; } fn orphan() {} #[test] fn t() { check!(); } }")],
        &[],
    ),
    (
        "shadowed_by_a_macro",
        &[("src/lib.rs", "#[cfg(test)] mod tests { use std::include as check; macro_rules! check { () => { () }; } fn orphan() {} #[test] fn t() { check!(); } }")],
        &[],
    ),
    (
        "a_function_named_include",
        &[("src/lib.rs", "pub mod util { pub fn include() {} }\npub fn run() { util::include(); }\n#[cfg(test)] mod other { use crate::util::include as check; }\n#[cfg(test)] mod tests { macro_rules! check { () => { () }; } fn orphan() {} #[test] fn t() { check!(); } }")],
        &["run"],
    ),
];

#[test]
fn a_name_include_has_somewhere_is_one_everywhere_known_limit() {
    for (case, files, expected) in INCLUDE_NAMES_POOL {
        assert_eq!(uncalled_among(files), *expected, "{case}");
    }
}
