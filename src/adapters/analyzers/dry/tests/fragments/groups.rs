use super::*;

#[test]
fn test_detect_fragments_includes_test_code() {
    // DRY-004 always runs on test code (the `ignore_tests` toggle was removed
    // in v1.4.0): a repeated statement window shared between a production fn
    // and a `#[cfg(test)]` helper is flagged.
    let groups = fragments_in(
        &[
            (
                "a.rs",
                r#"
            fn prod() {
                let x = 1;
                let y = x + 2;
                let z = y * x;
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            #[cfg(test)]
            mod tests {
                fn test_helper() {
                    let a = 1;
                    let b = a + 2;
                    let c = b * a;
                }
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    assert!(!groups.is_empty(), "test code must be included");
}

#[test]
fn test_detect_fragments_entry_has_lines() {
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
    if !groups.is_empty() {
        for entry in &groups[0].entries {
            assert!(entry.start_line > 0, "start_line should be > 0");
            assert!(entry.end_line >= entry.start_line, "end_line >= start_line");
        }
    }
}

#[test]
fn test_shared_fragments_empty() {
    use crate::adapters::analyzers::dry::fragment_groups::shared_fragments;
    assert!(shared_fragments(&[], 3).is_empty());
}

#[test]
fn test_fragment_group_statement_count() {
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
    for group in &groups {
        assert!(
            group.statement_count >= 3,
            "Fragment must have at least min_statements"
        );
    }
}

#[test]
fn test_detect_fragments_impl_method() {
    let groups = fragments_in(
        &[
            (
                "a.rs",
                r#"
            struct Foo;
            impl Foo {
                fn method(&self) {
                    let x = 1;
                    let y = x + 2;
                    let z = y * x;
                }
            }
        "#,
            ),
            (
                "b.rs",
                r#"
            struct Bar;
            impl Bar {
                fn method(&self) {
                    let a = 1;
                    let b = a + 2;
                    let c = b * a;
                }
            }
        "#,
            ),
        ],
        &low_threshold_config(),
    );
    assert!(
        !groups.is_empty(),
        "Should detect fragments in impl methods"
    );
}

#[test]
fn test_detect_fragments_three_way() {
    let parsed = super::super::three_matching_funcs();
    let groups = fragments(&parsed, &low_threshold_config());
    let locations: Vec<usize> = groups.iter().map(|g| g.entries.len()).collect();
    assert_eq!(locations, [3], "one group naming all three functions");
}

#[test]
fn fragment_entries_span_the_full_window() {
    // Two functions share a 3-statement window, each statement on its own line.
    // Every fragment entry must span from the first to the last statement line
    // (end_line > start_line). Guards the `start + stmt_count - 1` end-index
    // arithmetic in `build_groups` — a `+`/`/` there indexes past the
    // window, collapsing the span to a single line.
    let groups = fragments_in(
        &[
            (
                "a.rs",
                "fn foo() {\n    let x = 1;\n    let y = x + 2;\n    let z = y * x;\n}\n",
            ),
            (
                "b.rs",
                "fn bar() {\n    let a = 1;\n    let b = a + 2;\n    let c = b * a;\n}\n",
            ),
        ],
        &low_threshold_config(),
    );
    assert!(
        !groups.is_empty(),
        "a shared 3-statement window is a fragment"
    );
    for e in &groups[0].entries {
        assert!(
            e.end_line > e.start_line,
            "fragment entry must span multiple lines, got {}..{}",
            e.start_line,
            e.end_line
        );
    }
}
