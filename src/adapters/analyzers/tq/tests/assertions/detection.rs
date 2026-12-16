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
