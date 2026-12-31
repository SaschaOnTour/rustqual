use super::*;

#[test]
fn integration_test_entry_point_in_crate_tests_dir_not_dead_code() {
    // A `#[tokio::test]` entry point under a workspace crate's `tests/`
    // directory is an integration-test root that cargo compiles and
    // runs. It has no in-crate callers but must NOT be flagged as dead
    // code — the same treatment already applied to `#[test]` fns.
    let code = r#"
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn five_oh_two_twice_then_success_under_default_policy() { let x = 1; }
    "#;
    let parsed = vec![(
        "crates/sv-utility-retry/tests/integration.rs".to_string(),
        code.to_string(),
        syn::parse_file(code).expect("parse failed"),
    )];
    let cfg_test_files =
        crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths(&parsed);
    let warnings = dead_code_in(
        &parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &cfg_test_files,
    );
    assert!(
        warnings.is_empty(),
        "integration-test entry point must not be flagged as dead code: {warnings:?}"
    );
}

#[test]
fn cfg_test_mod_child_files_not_flagged() {
    // A function in an externally-declared `#[cfg(test)] mod X;` child file
    // is test code and must not be flagged as dead, across the three
    // module-resolution shapes: flat (`helpers.rs`), dir (`helpers/mod.rs`),
    // and non-mod parent (`foo.rs` → `foo/`). (label, parent_path,
    // parent_code, child_path, child_code, fn_not_flagged)
    let cases: &[(&str, &str, &str, &str, &str, &str)] = &[
        (
            "flat helpers.rs child",
            "src/mod.rs",
            r#"
            fn production_fn() { let x = 1; }
            #[cfg(test)]
            mod helpers;
            "#,
            "src/helpers.rs",
            "pub fn test_helper() { let x = 1; }",
            "test_helper",
        ),
        (
            "dir helpers/mod.rs child",
            "src/foo/mod.rs",
            r#"
            fn prod() { let x = 1; }
            #[cfg(test)]
            mod helpers;
            "#,
            "src/foo/helpers/mod.rs",
            "pub fn test_util() { let x = 1; }",
            "test_util",
        ),
        (
            "non-mod parent foo.rs → foo/",
            "src/foo.rs",
            r#"
            fn prod() { let x = 1; }
            #[cfg(test)]
            mod test_utils;
            "#,
            "src/foo/test_utils.rs",
            "pub fn helper() { let x = 1; }",
            "helper",
        ),
    ];
    for (label, parent_path, parent_code, child_path, child_code, fn_name) in cases {
        let warnings =
            dead_code_warnings(&parse2(parent_path, parent_code, child_path, child_code));
        assert!(
            !warnings.iter().any(|w| w.function_name() == *fn_name),
            "case {label}: {fn_name} in a #[cfg(test)] mod child must not be flagged; got {warnings:?}"
        );
    }
}

#[test]
fn test_cfg_test_mod_calls_classified_as_test() {
    // Parent declares #[cfg(test)] mod helpers; externally
    let parent_code = r#"
        fn used_by_test_helpers() { let x = 1; }
        fn used_by_production() { let y = 2; }
        fn caller() { used_by_production(); }
        #[cfg(test)]
        mod helpers;
    "#;
    // Child file calls used_by_test_helpers — should be a test call
    let child_code = r#"
        pub fn test_helper() { super::used_by_test_helpers(); }
    "#;
    let parent_ast = syn::parse_file(parent_code).expect("parse parent");
    let child_ast = syn::parse_file(child_code).expect("parse child");
    let parsed = vec![
        (
            "src/lib.rs".to_string(),
            parent_code.to_string(),
            parent_ast,
        ),
        (
            "src/helpers.rs".to_string(),
            child_code.to_string(),
            child_ast,
        ),
    ];
    let cfg_test_files =
        crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths(&parsed);
    let warnings = dead_code_in(
        &parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &cfg_test_files,
    );
    // used_by_test_helpers is only called from cfg(test) file → TestOnly
    let test_only: Vec<_> = warnings
        .iter()
        .filter(|w| w.kind == DeadCodeKind::TestOnly)
        .collect();
    assert!(
        test_only
            .iter()
            .any(|w| w.function_name() == "used_by_test_helpers"),
        "Function called only from cfg(test) file should be flagged as test-only"
    );
    // used_by_production is called from production code → not flagged
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "used_by_production"),
        "Function called from production should not be flagged"
    );
}

#[test]
fn a_function_inside_a_test_function_is_test_code() {
    let code = "#[test] fn t() { fn twice(n: u8) -> u8 { n * 2 } assert_eq!(twice(1), 2); }";
    let found = detect_unmarked(code);
    assert!(found.is_empty(), "{found:?}");
}
