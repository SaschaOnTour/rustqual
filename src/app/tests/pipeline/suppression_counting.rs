//! The suppression ratio and the count of suppressions that feeds it.

use crate::app::warnings::{check_suppression_ratio, count_all_suppressions};

// ── Suppression ratio tests ──────────────────────────────

#[test]
fn test_check_suppression_ratio_below() {
    // 1 out of 100 = 1%, below 5% threshold
    assert!(!check_suppression_ratio(100, 1, 0.05));
}

#[test]
fn test_check_suppression_ratio_above() {
    // 10 out of 100 = 10%, above 5% threshold
    assert!(check_suppression_ratio(100, 10, 0.05));
}

#[test]
fn test_check_suppression_ratio_zero_total() {
    assert!(!check_suppression_ratio(0, 0, 0.05));
}

#[test]
fn test_check_suppression_ratio_at_boundary() {
    // 5 out of 100 = exactly 5%, not exceeded (not strictly greater)
    assert!(!check_suppression_ratio(100, 5, 0.05));
}

#[test]
fn test_check_suppression_ratio_just_above() {
    // 6 out of 100 = 6%, above 5%
    assert!(check_suppression_ratio(100, 6, 0.05));
}

#[test]
fn test_count_all_suppressions_qual_only() {
    let source = "// qual:allow\nfn foo() {}\n// qual:allow(iosp)\nfn bar() {}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let mut supp = std::collections::HashMap::new();
    supp.insert(
        "test.rs".to_string(),
        vec![
            crate::findings::Suppression {
                spot: crate::domain::MarkerSpot::at(1),
                dimensions: vec![],
                reason: None,
                target: None,
            },
            crate::findings::Suppression {
                spot: crate::domain::MarkerSpot::at(3),
                dimensions: vec![crate::findings::Dimension::Iosp],
                reason: None,
                target: None,
            },
        ],
    );
    assert_eq!(count_all_suppressions(&supp, &parsed), 2);
}

#[test]
fn test_count_all_suppressions_rust_allow_only() {
    let source = "#[allow(dead_code)]\nfn unused() {}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let supp = std::collections::HashMap::new();
    assert_eq!(count_all_suppressions(&supp, &parsed), 1);
}

#[test]
fn test_count_all_suppressions_both_types() {
    let source = "#[allow(dead_code)]\nfn unused() {}\n// qual:allow(iosp)\nfn foo() {}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let mut supp = std::collections::HashMap::new();
    supp.insert(
        "test.rs".to_string(),
        vec![crate::findings::Suppression {
            spot: crate::domain::MarkerSpot::at(3),
            dimensions: vec![crate::findings::Dimension::Iosp],
            reason: None,
            target: None,
        }],
    );
    assert_eq!(count_all_suppressions(&supp, &parsed), 2);
}

#[test]
fn test_count_all_suppressions_test_code_excluded() {
    let source =
        "fn good() {}\n#[cfg(test)]\nmod tests {\n#[allow(dead_code)]\nfn test_helper() {}\n}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let supp = std::collections::HashMap::new();
    assert_eq!(count_all_suppressions(&supp, &parsed), 0);
}

#[test]
fn test_count_all_suppressions_allow_before_cfg_test_excluded() {
    // #[allow(dead_code)] directly before #[cfg(test)] is part of the test module
    let source = "#[allow(dead_code)]\n#[cfg(test)]\nmod tests {}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let supp = std::collections::HashMap::new();
    assert_eq!(count_all_suppressions(&supp, &parsed), 0);
}

#[test]
fn test_count_all_suppressions_allow_with_gap_counted() {
    // #[allow(dead_code)] with a gap before #[cfg(test)] is production code
    let source = "#[allow(dead_code)]\nfn foo() {}\n#[cfg(test)]\nmod tests {}";
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    let supp = std::collections::HashMap::new();
    assert_eq!(count_all_suppressions(&supp, &parsed), 1);
}
