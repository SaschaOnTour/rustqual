//! What makes a whole test assertion-free: empty bodies, calls, return
//! oracles, and which functions are considered at all.

use super::*;
use crate::adapters::analyzers::tq::TqWarningKind;

#[test]
fn test_without_assertion_emits_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                let x = 42;
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].kind, TqWarningKind::NoAssertion);
}

#[test]
fn test_empty_test_emits_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_empty() {}
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].function_name, "test_empty");
}

#[test]
fn quickcheck_bool_property_no_warning() {
    // The macro-expansion pre-pass surfaces `quickcheck! { fn p(x: u8) -> bool
    // { x < 100 } }` as a synthetic `#[test] fn p() -> bool { x < 100 }` (params
    // dropped). The boolean RETURN is the property's oracle — quickcheck checks
    // it holds for every generated input — so a bare-boolean body with no
    // assertion macro and no call must NOT be flagged TQ-001 assertion-free.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn small() -> bool { x < 100 }
        }
        "#,
    );
    assert!(
        warnings.is_empty(),
        "a `-> bool` property's boolean return is its assertion: {warnings:?}"
    );
}

#[test]
fn unit_return_without_assertion_still_warns() {
    // Guard the `-> bool` leniency above: it must be specific to a boolean
    // oracle. A normal unit-returning test with no assertion/call is still a
    // TQ-001 NoAssertion — the bool exemption must not leak to `()` tests.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn nothing() { let _x = 1 < 2; }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].kind, TqWarningKind::NoAssertion);
}

#[test]
fn test_non_test_function_ignored() {
    let warnings = parse_and_detect(
        r#"
        fn not_a_test() {
            let x = 42;
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_no_assertion_still_warns() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_nothing() {
                let _ = 42;
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].kind, TqWarningKind::NoAssertion);
}

#[test]
fn test_multiple_tests_mixed() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_good() {
                assert!(true);
            }
            #[test]
            fn test_bad() {
                let x = 42;
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].function_name, "test_bad");
}

#[test]
fn non_assertion_macro_alone_emits_warning() {
    // A non-assertion macro (`println!`) is not an assertion and is not a call,
    // so a test whose only statement is one must still be flagged — guards
    // `is_assertion_macro` against blanket-accepting every macro.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                println!("hi");
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].kind, TqWarningKind::NoAssertion);
}

#[test]
fn method_call_only_no_warning() {
    // A test whose only effect is a *method* call (no free-function call, no
    // assertion) is still exercising code — guards `visit_expr_method_call`.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                1u32.count_ones();
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

/// An item the test declares is not the test: what it asserts or calls counts
/// only through a call from the test, and that call counts already.
#[test]
fn an_item_declared_in_a_test_lends_it_no_assertion() {
    for item in [
        "fn hidden() { assert!(true); }",
        "struct H; impl H { fn check() { assert!(true); } }",
        "trait T { fn check() { assert!(true); } }",
        "mod m { fn check() { assert!(true); } }",
        "fn hidden() { run(); }",
        // A local variable of its name runs nothing (#89 R3-12).
        "fn hidden() { assert!(true); } let hidden = 0; let _ = hidden + 1;",
        "fn hidden() { assert!(true); } let hidden = 0; let _ = format!(\"{}{hidden}\", hidden);",
        "fn hidden() { assert!(true); } for hidden in 0..2 { let _ = hidden; }",
        "fn hidden() { assert!(true); } let f = |hidden: u8| hidden; let _ = f;",
        "fn hidden() { assert!(true); } if let [hidden] = [1] { let _ = hidden; }",
        "fn hidden() { assert!(true); } match 1 { hidden => { let _ = hidden; } }",
        "fn hidden() { assert!(true); } while let Some(hidden) = None::<u8> { let _ = hidden; }",
        // Marked unused or not, it never runs.
        "fn _compiles() { run(); }",
        "#[allow(dead_code)] fn compiles() { assert!(true); }",
    ] {
        let code = format!("#[test]\nfn t() {{ {item} }}\n");
        let warnings = parse_and_detect(&code);
        assert_eq!(warnings.len(), 1, "{item}");
    }
    let called = "#[test]\nfn t() { fn check() { assert!(true); } check(); }\n";
    assert!(parse_and_detect(called).is_empty());
}

#[test]
fn an_item_the_test_names_lends_it_what_it_asserts() {
    // A value of a local type runs its `Drop`; a function handed to a macro
    // by name may be called there; one local function may call another.
    for code in [
        "struct G; impl Drop for G { fn drop(&mut self) { assert!(true); } } let _g = G;",
        "fn go() -> u8 { run() } check!(go);",
        "const C: () = assert!(true);",
        "fn outer() { inner() } fn inner() { assert!(true); } outer();",
        "mod m { pub fn check() { assert!(true); } } m::check();",
        "fn range(x: i32) -> bool { run(x) } macro_rules! t { ($x:expr) => {{ assert!(range($x)); }}; } t!(1);",
        "fn go() { run() } const F: fn() = go; F();",
        // A binding in another block hides nothing here.
        "fn hidden() { assert!(true); } { let hidden = 0; let _ = hidden; } hidden();",
        "fn hidden() { assert!(true); } let f = hidden; let hidden = 0; let _ = hidden; f();",
        "fn hidden() { assert!(true); } let hidden = hidden; hidden();",
        // A trait impl implements the trait, named or not.
        "struct L; impl Tr for L { fn go(&self) { run(); } }",
    ] {
        let code = format!("#[test]\nfn t() {{ {code} }}\n");
        assert!(parse_and_detect(&code).is_empty(), "{code}");
    }
}
