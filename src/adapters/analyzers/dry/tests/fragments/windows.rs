use super::*;

#[test]
fn fragments_in_cfg_test_companion_file_flagged() {
    // Since v1.4.0 DRY-004 runs on test code too. A `#![cfg(test)]`
    // companion file (no `tests/` path segment) is test code, and its
    // repeated statement windows ARE flagged.
    let code = r#"
        #![cfg(test)]
        fn helper_a() {
            let x = 1;
            let y = x + 2;
            let z = y * x;
        }
        fn helper_b() {
            let x = 1;
            let y = x + 2;
            let z = y * x;
        }
    "#;
    let parsed = vec![(
        "src/foo_tests.rs".to_string(),
        code.to_string(),
        syn::parse_file(code).expect("parse failed"),
    )];
    let groups = fragments(&parsed, &low_threshold_config());
    assert!(
        !groups.is_empty(),
        "fragments in a #![cfg(test)] file must be flagged: {groups:?}"
    );
}

#[test]
fn test_detect_fragments_empty() {
    let parsed = parse("");
    let config = low_threshold_config();
    let groups = fragments(&parsed, &config);
    assert!(groups.is_empty());
}

#[test]
fn test_detect_fragments_no_match() {
    let groups = fragments_in(
        &[
            (
                "a.rs",
                r#"
            fn foo() {
                let x = 1;
                let y = x + 2;
                let z = y * x;
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            fn bar() {
                let a = "hello";
                let b = a.len();
                if b > 0 { return; }
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    assert!(groups.is_empty(), "Different structures should not match");
}

#[test]
fn test_detect_fragments_matching_statements() {
    let groups = fragments_in(
        &[
            (
                "a.rs",
                r#"
            fn foo() {
                let x = 1;
                let y = x + 2;
                let z = y * x;
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            fn bar() {
                let a = 1;
                let b = a + 2;
                let c = b * a;
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    assert!(!groups.is_empty(), "Should detect matching fragment");
    assert_eq!(groups[0].entries.len(), 2);
}

#[test]
fn test_detect_fragments_cross_file() {
    let groups = fragments_in(
        &[
            (
                "module_a.rs",
                r#"
            fn process_a() {
                let x = 1;
                let y = x + 2;
                let z = y * x;
                let w = z + 1;
            }
        "#,
            ),
            (
                "module_b.rs",
                r#"
            fn process_b() {
                let a = 1;
                let b = a + 2;
                let c = b * a;
                let d = c + 1;
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    assert!(!groups.is_empty());
    if let Some(g) = groups.first() {
        let files: std::collections::HashSet<&str> =
            g.entries.iter().map(|e| e.file.as_str()).collect();
        assert!(
            files.len() >= 2,
            "Fragment entries should come from different files"
        );
    }
}

#[test]
fn test_detect_fragments_same_function_excluded() {
    let parsed = parse(
        r#"
        fn foo() {
            let x = 1;
            let y = x + 2;
            let z = y * x;
            let a = 1;
            let b = a + 2;
            let c = b * a;
        }
    "#,
    );
    let config = low_threshold_config();
    let groups = fragments(&parsed, &config);
    assert!(
        groups.is_empty(),
        "Same-function duplicates should be excluded"
    );
}

#[test]
fn test_detect_fragments_merges_adjacent() {
    let groups = fragments_in(
        &[
            (
                "a.rs",
                r#"
            fn foo() {
                let x = 1;
                let y = x + 2;
                let z = y * x;
                let w = z + 1;
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            fn bar() {
                let a = 1;
                let b = a + 2;
                let c = b * a;
                let d = c + 1;
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    // Windows [0,1,2] and [1,2,3] both match → merge into 4-statement fragment
    if !groups.is_empty() {
        assert!(
            groups.iter().any(|g| g.statement_count >= 4),
            "Adjacent windows should merge: got counts {:?}",
            groups.iter().map(|g| g.statement_count).collect::<Vec<_>>()
        );
    }
}

#[test]
fn test_detect_fragments_too_few_statements() {
    assert_no_fragments(
        &[
            ("a.rs", "fn foo() { let x = 1; let y = 2; }"),
            ("b.rs", "fn bar() { let a = 1; let b = 2; }"),
        ],
        &DuplicatesConfig {
            min_statements: 3,
            ..low_threshold_config()
        },
        "Functions with <min_statements should produce no fragments",
    );
}

#[test]
fn test_detect_fragments_below_min_tokens() {
    assert_no_fragments(
        &[
            (
                "a.rs",
                r#"
            fn foo() {
                let x = 1;
                let y = 2;
                let z = 3;
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            fn bar() {
                let a = 1;
                let b = 2;
                let c = 3;
            }
        "#,
            ),
        ],
        &DuplicatesConfig {
            min_tokens: 100,
            ..low_threshold_config()
        },
        "Windows below min_tokens should be excluded",
    );
}
