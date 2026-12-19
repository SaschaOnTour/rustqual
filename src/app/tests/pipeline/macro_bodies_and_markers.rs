//! End to end: when the body of a `macro_rules!` spends the `qual:api` of a
//! function it names. It does where production invokes the macro.

use super::analysed_as;

/// How many markers are reported when `config` has one.
fn spent_markers(definition: &str, body: &str) -> usize {
    let code = format!(
        "// qual:api\npub fn config() -> u8 {{ 1 }}\n{definition}\n\
         pub fn run() -> u8 {{ {body} }}"
    );
    let findings = analysed_as("src/lib.rs", &code).findings;
    findings.orphan_suppressions.len()
}

/// Production does not run `config` here.
const KEEPS_THE_MARKER: &[(&str, &str)] = &[
    (
        "the body of a macro nobody invokes",
        "{ macro_rules! unused { () => { config() }; } 1 }",
    ),
    (
        "the body of a macro only another unused one invokes",
        "{ macro_rules! a { () => { config() }; } macro_rules! b { () => { a!() }; } 1 }",
    ),
    (
        "the body of a macro only quoted code invokes",
        "{ macro_rules! a { () => { config() }; } let t = quote! { a!() }; 1 }",
    ),
    (
        "the body of a macro that shares its name with a function called",
        "{ macro_rules! wrap { () => { config() }; } wrap(1) }",
    ),
    (
        "the body of a macro only tests invoke",
        "{ macro_rules! a { () => { config() }; } #[cfg(test)] a!(); 1 }",
    ),
    (
        "the body of a macro whose name foreign syntax holds",
        "{ macro_rules! a { () => { config() }; } ext::grammar! { x a | (b) }; 1 }",
    ),
    (
        "a local a macro body sees",
        "{ let config = || 1; macro_rules! a { () => { config() }; } a!() }",
    ),
    (
        "a local a macro body with a parameter sees",
        "{ let config = || 1; macro_rules! a { ($x:expr) => { config() + $x }; } a!(1) }",
    ),
    (
        "an invocation a macro body quotes",
        "{ macro_rules! a { () => { config() }; } \
           macro_rules! b { ($($x:tt)*) => { struct S $($x)* ; quote! { a!() } }; } b!() }",
    ),
    (
        "one of two macros of a name",
        "{ macro_rules! a { () => { config() }; } macro_rules! a { () => { 1 }; } a!() }",
    ),
    (
        "a macro of the standard library named like an own one",
        "{ macro_rules! dbg { () => { config() }; } std::dbg!(1) }",
    ),
    (
        "a macro of another crate named like an own one",
        "{ macro_rules! debug { () => { config() }; } log::debug!(1) }",
    ),
    (
        "a macro of another crate named like one that calls what it is given",
        "{ macro_rules! debug { ($f:expr) => { $f() }; } log::debug!(config) }",
    ),
];

#[test]
fn a_macro_body_production_does_not_run_spends_no_marker() {
    for (label, body) in KEEPS_THE_MARKER {
        assert_eq!(spent_markers("", body), 0, "{label}");
    }
}

#[test]
fn the_body_of_an_invoked_macro_spends_the_marker() {
    for (definition, invocation) in [
        ("macro_rules! a { () => { config() }; }", "a!()"),
        ("macro_rules! a { () => { config() }; }", "crate::a!()"),
        (
            "macro_rules! a { ($x:expr) => { config() + $x }; }",
            "a!(1)",
        ),
        (
            "macro_rules! a { () => { config() }; } macro_rules! b { ($x:expr) => { a!() + $x }; }",
            "b!(1)",
        ),
        (
            "macro_rules! a { () => { config() }; }",
            "ext::map! { \"a\" => @ a!() }",
        ),
        (
            "macro_rules! a { () => { config() }; } \
             macro_rules! b { ($($x:tt)*) => { struct S $($x)* ; fn f() { a!(); } }; }",
            "b!()",
        ),
        // The second rule, behind one that does not read as Rust.
        (
            "macro_rules! a { ($($x:tt)*) => { struct S $($x)* ; }; () => { config() } }",
            "a!(1)",
        ),
        // The local comes after the definition.
        (
            "",
            "{ macro_rules! a { () => { config() }; } let config = || 1; a!() }",
        ),
        // Code outside the workspace may invoke it.
        (
            "#[macro_export] macro_rules! a { () => { config() }; }",
            "1",
        ),
    ] {
        let orphans = spent_markers(definition, invocation);
        assert_eq!(orphans, 1, "{definition} {invocation}");
    }
}

#[test]
fn a_function_only_an_unused_macro_calls_is_not_untested() {
    let code = "pub fn helper() -> u8 { 1 }\nmacro_rules! unused { () => { helper() }; }\n\
                fn main() {}";
    let findings = analysed_as("src/main.rs", code).findings;
    assert!(
        findings.test_quality.is_empty(),
        "{:?}",
        findings.test_quality
    );
}
