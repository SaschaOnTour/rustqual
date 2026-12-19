use super::*;

// ── forbidden_error_variant_contains ──────────────────────────────────

#[test]
fn error_variant_substring_flagged_via_naming() {
    // File-local error type matched by naming convention (ends in `Error`).
    let mut rule = empty();
    rule.forbidden_error_variant_contains = vec!["syn::".into()];
    let src = r#"
        pub enum MyError {
            Parse(syn::Error),
            Other(String),
        }
        pub trait Svc { fn f(&self) -> Result<(), MyError>; }
    "#;
    let hits = run("any.rs", src, &rule);
    assert_eq!(checks(&hits), vec!["error_variant"]);
}

#[test]
fn error_variant_check_inspects_the_named_enum_not_the_first_one() {
    // `find_enum_in_file` must match the error enum BY NAME. A decoy enum
    // declared first carries the forbidden `syn::` field; the method's
    // actual error type (`MyError`, declared second) is clean. Pins the
    // `e.ident == name` match guard against `true` (which would pick the
    // first enum and wrongly flag it).
    let mut rule = empty();
    rule.forbidden_error_variant_contains = vec!["syn::".into()];
    let src = r#"
        pub enum DecoyError { Bad(syn::Error) }
        pub enum MyError { Clean(String) }
        pub trait Svc { fn f(&self) -> Result<(), MyError>; }
    "#;
    let hits = run("any.rs", src, &rule);
    assert!(
        checks(&hits).is_empty(),
        "must inspect MyError (clean), not the first-declared DecoyError: {hits:?}"
    );
}

#[test]
fn several_error_enums_are_reported_in_the_same_order_every_time() {
    let mut rule = empty();
    rule.forbidden_error_variant_contains = vec!["syn::".into()];
    let names = ["DError", "AError", "EError", "BError", "CError"];
    let enums = names.map(|name| format!("pub enum {name} {{ Parse(syn::Error) }}"));
    let methods = names.map(|name| format!("fn {name}(&self) -> Result<(), {name}>;"));
    let src = format!(
        "{} pub trait Svc {{ {} }}",
        enums.concat(),
        methods.concat()
    );
    let found = || -> Vec<String> {
        let hits = run("any.rs", &src, &rule).into_iter();
        hits.map(|hit| format!("{:?}", hit.kind)).collect()
    };
    let first = found();
    assert_eq!(first.len(), names.len());
    assert!((0..20).all(|_| found() == first));
}
