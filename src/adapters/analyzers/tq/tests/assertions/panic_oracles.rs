//! When a `panic!` counts as a test's oracle: only under `#[should_panic]`.

use super::*;
use crate::adapters::analyzers::tq::TqWarningKind;

#[test]
fn test_should_panic_with_panic_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            #[should_panic]
            fn test_something() {
                panic!("expected");
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_should_panic_without_panic_emits_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            #[should_panic]
            fn test_something() {
                let x = 42;
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
}

#[test]
fn should_panic_with_expression_position_panic_no_warning() {
    // A `panic!` in expression position drives the `== "panic"` check inside
    // `visit_expr_macro`; combined with `#[should_panic]` it is a valid oracle.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            #[should_panic]
            fn test_something() {
                let _ = panic!("boom");
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn panic_without_should_panic_attr_emits_warning() {
    // A `panic!` only counts as an oracle when the test is `#[should_panic]`.
    // Without that attribute, a panic-only test has no real assertion and must
    // be flagged — guards `has_should_panic_attr` against returning `true`.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                panic!("boom");
            }
        }
        "#,
    );
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].kind, TqWarningKind::NoAssertion);
}
