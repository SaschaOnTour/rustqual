//! A function declared where only a test build compiles it is test code for
//! every reader: under a `#[cfg(test)]` statement, field or variant, as under
//! a `#[cfg(test)]` item (#89 R3-10).

use super::dead_and_stale;

/// `h` is declared and called in a test-only spot: neither dead nor called
/// by tests alone, since it is a test's own code.
#[test]
fn a_function_in_a_test_only_spot_is_test_code() {
    for spot in [
        "pub fn run() -> u8 {\n    #[cfg(test)]\n    {\n        fn h() {}\n        h();\n    }\n    1\n}\n",
        "pub struct S {\n    #[cfg(test)]\n    pub a: [u8; { fn h() -> usize { 1 } h() }],\n    pub b: u8,\n}\n",
        "pub enum E {\n    #[cfg(test)]\n    A = { fn h() -> isize { 1 } h() },\n    B = 2,\n}\n",
        "pub fn run(x: u8) -> u8 {\n    match x {\n        #[cfg(test)]\n        0 => { fn h() -> u8 { 1 } h() }\n        _ => 1,\n    }\n}\n",
        "pub fn run() -> [u8; 2] {\n    [1, #[cfg(test)] { fn h() -> u8 { 1 } h() }]\n}\n",
    ] {
        let code = format!("// qual:api\n{spot}");
        assert_eq!(dead_and_stale(&code), (0, 0), "{spot}");
    }
}

/// The same spot without the attribute is production code: an unused `h`
/// there is dead.
#[test]
fn a_function_in_a_production_spot_is_judged() {
    let code = "// qual:api\npub fn run() -> u8 {\n    {\n        fn h() {}\n    }\n    1\n}\n";
    assert_eq!(dead_and_stale(code), (1, 0));
}
