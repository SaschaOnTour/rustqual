//! A function in an inline module, a trait or another function is named in
//! that scope (`a::go`, `T::m`), wherever on its line its finding stands, in
//! every format; a finding of the scope around it is not its finding.

use super::identity::{assert_named, owners, project};
use super::run;

const PLAIN: &str = "[test_quality]\nenabled = false\n";

/// Three functions `go` in three inline modules on one line: each finding is
/// named with its module, in the list and in `json`.
#[test]
fn a_function_in_an_inline_module_is_named_with_its_module() {
    let arms = "match e { E::A => 1, E::B => 0, E::C => 2 }";
    let lib = format!(
        "pub enum E {{ A, B, C }}\n{}\n",
        ["a", "b", "c"]
            .map(|m| format!(
                "pub mod {m} {{ use super::E; pub fn go(e: &E) -> i32 {{ {arms} }} }}"
            ))
            .join(" ")
    );
    let dir = project(&lib, PLAIN);
    let listed = run(dir.path(), &["--findings"]);
    let expected = ["a::go", "b::go", "c::go"];
    assert_eq!(owners(&listed, "REPEATED_MATCH", 2), expected, "{listed}");
    assert_eq!(owners(&listed, "DEAD_CODE", 2), expected, "{listed}");
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let mut matched: Vec<&str> = json["repeated_matches"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["function_name"].as_str())
        .collect();
    matched.sort_unstable();
    assert_eq!(matched, expected, "{json}");
}

/// Repeated matches in the default methods of a trait are found, and named
/// after the method, also where the trait stands inside a function.
#[test]
fn a_repeated_match_in_a_default_method_is_named_after_it() {
    let arms = "match e { E::A => 1, E::B => 0, E::C => 2 }";
    let methods: String = ["a", "b", "c"]
        .map(|f| format!("fn {f}(e: &E) -> i32 {{ {arms} }}\n"))
        .concat();
    let alone = format!("pub enum E {{ A, B, C }}\npub trait T {{\n{methods}}}\n");
    let inside =
        format!("pub enum E {{ A, B, C }}\npub fn outer() {{ trait T {{\n{methods}}} }}\n");
    let expected: &[(&str, usize, &[&str])] = &[
        ("REPEATED_MATCH", 3, &["T::a"]),
        ("REPEATED_MATCH", 4, &["T::b"]),
        ("REPEATED_MATCH", 5, &["T::c"]),
    ];
    assert_named(&alone, PLAIN, expected);
    assert_named(&inside, PLAIN, expected);
}

/// A wildcard import in a function body is that function's finding; one at
/// module level names no function, also where a function shares its line.
#[test]
fn a_wildcard_import_in_a_body_is_named_after_its_function() {
    let expected: &[(&str, usize, &[&str])] = &[("WILDCARD", 1, &["run"])];
    assert_named(
        "pub fn run() -> u8 { use std::cmp::*; max(1, 2) }\n",
        PLAIN,
        expected,
    );
    let expected: &[(&str, usize, &[&str])] = &[("WILDCARD", 1, &[""])];
    assert_named(
        "use std::cmp::*; pub fn run() -> u8 { max(1, 2) }\n",
        PLAIN,
        expected,
    );
}

/// A method of a type written in parentheses is named with the type; one of
/// a type no path names (`dyn T`, `&A`) as Rust qualifies it, `<dyn T>::q`.
#[test]
fn a_method_is_named_with_its_type_however_the_type_is_written() {
    let lib = "pub struct A;\npub trait T {}\n\
               impl (A) { pub fn q(&self) -> u8 { 1 } }\n\
               impl dyn T { pub fn q(&self) -> u8 { 2 } }\n\
               impl<'a> (&'a A) { pub fn r(&self) -> u8 { 3 } }\n";
    let expected: &[(&str, usize, &[&str])] = &[
        ("SRP_STRUCTURAL", 3, &["A::q"]),
        ("SRP_STRUCTURAL", 4, &["<dyn T>::q"]),
        ("SRP_STRUCTURAL", 5, &["<&'a A>::r"]),
    ];
    assert_named(lib, PLAIN, expected);
}
