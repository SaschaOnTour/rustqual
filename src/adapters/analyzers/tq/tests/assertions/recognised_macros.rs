//! Which macros count as an assertion, built in or configured.

use super::*;
use crate::adapters::analyzers::tq::TqWarningKind;

#[test]
fn test_with_assert_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                assert!(true);
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_with_assert_eq_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                assert_eq!(1, 1);
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_debug_assert_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                debug_assert!(true);
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_prop_assert_no_warning() {
    // proptest's `prop_assert!` / `prop_assert_eq!` are assertions too — a
    // property test that uses only them must not be flagged TQ_NO_ASSERT.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn prop_something() {
                prop_assert_eq!(1, 1);
            }
        }
        "#,
    );
    assert!(
        warnings.is_empty(),
        "prop_assert_eq! must count as an assertion: {warnings:?}"
    );
}

#[test]
fn test_assert_ne_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                assert_ne!(1, 2);
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_assert_prefixed_custom_macro_no_warning() {
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_approx() {
                assert_relative_eq!(1.0, 1.0001, epsilon = 0.01);
            }
        }
        "#,
    );
    assert!(
        warnings.is_empty(),
        "assert_relative_eq! should be recognized by prefix"
    );
}

#[test]
fn test_extra_assertion_macro_config() {
    // The config must MATTER: `verify!` is not a built-in assertion (no
    // `assert`/`debug_assert` prefix), so without the extras it triggers
    // TQ-001; only the `extra_assertion_macros = ["verify"]` config makes it
    // count. Asserting only the configured-on case would pass even if every
    // macro were blanket-accepted — pin both sides.
    let source = r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_custom() {
                verify!(result.is_ok());
            }
        }
        "#;
    let without = parse_and_detect(source);
    assert_eq!(
        without.len(),
        1,
        "verify! is NOT a built-in assertion → TQ-001 without the config"
    );
    assert_eq!(without[0].kind, TqWarningKind::NoAssertion);

    let extras = vec!["verify".to_string()];
    let warnings = parse_and_detect_with_extras(source, &extras);
    assert!(
        warnings.is_empty(),
        "verify! in extra_assertion_macros should be recognized"
    );
}

#[test]
fn expression_position_assertion_no_warning() {
    // An assertion in *expression* position (`let _ = assert_eq!(…)`) is an
    // `Expr::Macro`, not a `Stmt::Macro` — exercises `visit_expr_macro`.
    let warnings = parse_and_detect(
        r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn test_something() {
                let _ = assert_eq!(1, 1);
            }
        }
        "#,
    );
    assert!(warnings.is_empty());
}
