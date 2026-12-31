//! Code no one sees in test code: what a macro of another crate writes
//! without being handed a name (`test_suite!()`), or what `include!` puts in
//! place, may call any function of the file's test code by name.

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
fn a_method_beside_such_a_macro_vouches_for_no_namesake() {
    // Generated tests call free helpers of their file; a method of the file
    // named like a production function (`Logger::flush`) is no use of it.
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
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        ["flush", "drain"]
    );
}
