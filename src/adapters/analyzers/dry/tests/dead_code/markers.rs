use super::*;

// ── API marker tests ─────────────────────────────────────────

#[test]
fn test_api_function_excluded_from_dead_code() {
    let code = r#"
        // qual:api
        pub fn public_api() { let x = 1; }

        // spacer to move internal_unused outside annotation window
        // another spacer line
        fn internal_unused() { let y = 2; }
    "#;
    let warnings = detect_marked(code, &[2], &[], &HashSet::new());
    let names: Vec<&str> = warnings.iter().map(|w| w.function_name.as_str()).collect();
    assert!(
        !names.contains(&"public_api"),
        "API-marked function should be excluded"
    );
    assert!(
        names.contains(&"internal_unused"),
        "Non-API function should still be flagged"
    );
}

#[test]
fn test_api_does_not_count_as_suppression() {
    // Verify parse_suppression returns None for qual:api
    assert!(crate::findings::parse_suppression(1, "// qual:api").is_none());
}

// ── Test-helper marker tests ─────────────────────────────────

#[test]
fn test_helper_marker_suppresses_testonly_dead_code() {
    // Helper is called from a test module but not production. Without
    // the marker it would produce a TestOnly finding; with the marker
    // it is silenced (but other checks would still apply).
    let code = r#"
        // qual:test_helper
        pub fn shared_asserter(x: i32) {
            let _ = x + 1;
        }

        #[cfg(test)]
        mod tests {
            use super::shared_asserter;
            #[test]
            fn t1() { shared_asserter(1); }
        }
    "#;
    let cfg_test_files = collect_cfg_test_file_paths(&parse(code));
    let warnings = detect_marked(code, &[], &[2], &cfg_test_files);
    let names: Vec<&str> = warnings.iter().map(|w| w.function_name.as_str()).collect();
    assert!(
        !names.contains(&"shared_asserter"),
        "test-helper-marked function should be excluded from dead code, got {names:?}"
    );
}

#[test]
fn test_helper_marker_does_not_suppress_uncalled() {
    // `// qual:test_helper` narrowly silences the TestOnly variant
    // of dead code — not the Uncalled variant. A function marked as
    // test_helper but with no callers anywhere (including tests) is
    // still worth flagging: the marker is likely stale or placed on
    // the wrong function. This is the counterpart to
    // `test_helper_marker_suppresses_testonly_dead_code` — both
    // together specify the full semantics.
    let code = r#"
        // qual:test_helper
        pub fn marked_but_not_called() { let _ = 1; }

        // spacer to move unmarked out of annotation window
        // another spacer line
        fn unmarked_and_uncalled() { let _ = 2; }
    "#;
    let warnings = detect_marked(code, &[], &[2], &HashSet::new());
    let uncalled = names_of_kind(&warnings, DeadCodeKind::Uncalled);
    assert!(
        uncalled.contains(&"marked_but_not_called"),
        "test_helper on a function with no callers must still flag as Uncalled, got {uncalled:?}"
    );
    assert!(
        uncalled.contains(&"unmarked_and_uncalled"),
        "unmarked uncalled function must still flag, got {uncalled:?}"
    );
}
