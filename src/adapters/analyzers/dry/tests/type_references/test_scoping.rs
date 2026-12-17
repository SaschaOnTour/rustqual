use super::*;

#[test]
fn test_and_production_references_are_kept_apart() {
    // A type used only from `#[cfg(test)]` code is test-only, which is a
    // different finding from "used nowhere".
    let code = "fn prod() { let _ = Used::new(); }\n\
                #[cfg(test)]\nmod tests { fn t() { let _ = OnlyInTests::new(); } }";
    let (production, tests) = split_refs("src/lib.rs", code, &[]);
    assert!(production.contains("Used") && !production.contains("OnlyInTests"));
    assert!(tests.contains("OnlyInTests"));
}

#[test]
fn a_whole_test_file_contributes_only_test_references() {
    let code = "fn helper() { let _ = Fixture::new(); }";
    let (production, tests) = split_refs("tests/it.rs", code, &["tests/it.rs"]);
    assert!(!production.contains("Fixture"));
    assert!(tests.contains("Fixture"));
}

#[test]
fn test_context_stays_sticky_through_nested_modules() {
    // A reference from a helper module nested inside `#[cfg(test)] mod` must
    // stay a test reference. If stickiness regressed, those references would
    // count as production and silently suppress every test-only finding.
    let code = "#[cfg(test)]\nmod tests { mod helpers { fn f() { let _ = Fixture; } } }";
    let (production, tests) = split_refs("src/lib.rs", code, &[]);
    assert!(
        !production.contains("Fixture"),
        "nested test helper is test code"
    );
    assert!(tests.contains("Fixture"));
}

#[test]
fn a_name_value_attribute_still_contributes_its_value() {
    // Overriding `visit_meta_name_value` for doc comments replaced syn's
    // default, which visited the value expression. Any other name-value
    // attribute would then contribute nothing — under-collection, which is the
    // direction that invents findings.
    assert!(refs("#[cfg_attr(feature = \"x\", derive(Trace))]\npub struct S;").contains("Trace"));
    let via_macro = refs("#[doc = include_str!(\"api.md\")]\npub fn f() {}");
    assert!(
        via_macro.contains("include_str"),
        "the value expression is walked even when it is not a literal: {via_macro:?}"
    );
}

/// `(production, test)` sets for a fixture declaring `Fixture` and referring to
/// it from a `#[cfg(test)]` node of the given shape.
fn scoped_by(shape: &str) -> (HashSet<String>, HashSet<String>) {
    split_refs("src/lib.rs", &format!("pub struct Fixture;\n{shape}"), &[])
}

/// Every shape that reaches the reference collector through a different
/// dispatch. One missed dispatch means a reference from test-only code lands in
/// the production set — where it suppresses the test-only finding entirely.
const SCOPED_SHAPES: &[(&str, &str)] = &[
    (
        "free const",
        "#[cfg(test)] const CHECK: fn(Fixture) = |_| {};",
    ),
    ("free struct", "#[cfg(test)] struct Holder(Fixture);"),
    ("use item", "#[cfg(test)] use crate::inner::Fixture;"),
    (
        "associated const",
        "struct H; impl H { #[cfg(test)] const C: Option<Fixture> = None; }",
    ),
    (
        "associated type",
        "trait T { #[cfg(test)] type Out = Fixture; }",
    ),
    ("struct field", "struct H { #[cfg(test)] f: Fixture }"),
    ("enum variant", "enum E { #[cfg(test)] V(Fixture) }"),
    (
        "foreign item",
        "extern \"C\" { #[cfg(test)] fn f(x: Fixture); }",
    ),
    (
        "let statement",
        "fn production() { #[cfg(test)] let _ = Fixture; }",
    ),
    (
        "statement macro",
        "fn production() { #[cfg(test)] println!(\"{}\", Fixture); }",
    ),
    (
        "match arm",
        "fn production(v: u8) { match v { #[cfg(test)] 0 => { let _ = Fixture; } _ => {} } }",
    ),
    (
        "expression statement",
        "fn production() { #[cfg(test)] consume(Fixture); }",
    ),
    (
        "array element",
        "fn production() { let _ = [ #[cfg(test)] Fixture ]; }",
    ),
    (
        "call argument",
        "fn production() { consume( #[cfg(test)] Fixture ); }",
    ),
    (
        "struct field value",
        "fn production() { let _ = Config { #[cfg(test)] f: Fixture }; }",
    ),
    (
        "struct pattern field",
        "fn production(c: C) { let C { #[cfg(test)] f: Fixture } = c; }",
    ),
    (
        "bare fn argument",
        "pub type Callback = fn(#[cfg(test)] Fixture);",
    ),
    (
        "generic type parameter default",
        "pub struct Holder<#[cfg(test)] T = Fixture>(#[cfg(test)] core::marker::PhantomData<T>);",
    ),
];

#[test]
fn test_context_switches_on_every_attributed_node_kind() {
    for (label, shape) in SCOPED_SHAPES {
        let (production, _) = scoped_by(shape);
        assert!(
            !production.contains("Fixture"),
            "{label}: a #[cfg(test)] node must not contribute a production reference: {production:?}"
        );
    }
}
