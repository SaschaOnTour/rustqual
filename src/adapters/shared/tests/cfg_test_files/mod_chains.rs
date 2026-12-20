use super::*;

const PROPAGATION_AND_PACKAGE_ROOT_CASES: &[ClassifyCase] = &[
    // Propagation bug: a test-file's OWN sub-module must inherit cfg-test
    // status. Previously only tests/mod.rs was tagged; golden.rs was
    // treated as production and its helper falsely reported as dead code.
    (
        "cfg-test status propagates transitively through a mod chain",
        &[
            ("src/parent.rs", "#[cfg(test)]\nmod tests;"),
            ("src/parent/tests/mod.rs", "mod golden;"),
            (
                "src/parent/tests/golden.rs",
                "pub fn helper() -> u32 { 42 }",
            ),
        ],
        &["src/parent/tests/mod.rs", "src/parent/tests/golden.rs"],
        &[],
    ),
    // Edge case: a real package whose path contains an EARLIER `tests`
    // segment (`fixtures/tests/retry/`). The owner of its own `tests/` is
    // the package root; the outer `fixtures/tests/other.rs` (no package
    // root there) must still NOT be classified.
    (
        "a package nested under an outer `tests` segment classifies its own tests/",
        &[
            ("fixtures/tests/retry/src/lib.rs", "pub fn run() {}"),
            (
                "fixtures/tests/retry/tests/integration.rs",
                "#[test] fn it() {}",
            ),
            ("fixtures/tests/other.rs", "pub fn outer() {}"),
        ],
        &["fixtures/tests/retry/tests/integration.rs"],
        &["fixtures/tests/other.rs"],
    ),
];

#[test]
fn cfg_test_classification_propagates_and_honours_package_roots() {
    assert_classification(PROPAGATION_AND_PACKAGE_ROOT_CASES);
}

#[test]
fn cfg_test_propagation_does_not_tag_unrelated_files() {
    // Negative case: a regular `mod foo;` in a production file must
    // not become cfg-test just because the fix now propagates through
    // cfg-test parents.
    let prod_code = r#"
        mod helpers;
    "#;
    let helpers_code = r#"
        pub fn util() {}
    "#;
    let parsed = vec![
        (
            "src/prod.rs".to_string(),
            prod_code.to_string(),
            syn::parse_file(prod_code).unwrap(),
        ),
        (
            "src/prod/helpers.rs".to_string(),
            helpers_code.to_string(),
            syn::parse_file(helpers_code).unwrap(),
        ),
    ];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        !result.contains("src/prod/helpers.rs"),
        "production sub-module must not be cfg-test: {result:?}"
    );
}

#[test]
fn src_tests_dir_reached_via_cfg_test_mod_still_classified() {
    // The flip side: when a `src/**/tests/` file IS reached through a
    // `#[cfg(test)] mod tests;` chain it must still be cfg-test — that
    // path comes from the mod-chain detector, not the integration-path
    // heuristic, so tightening the heuristic must not regress it.
    let parent_code = r#"
        #[cfg(test)]
        mod tests;
    "#;
    let child_code = "pub fn helper() -> u32 { 42 }";
    let parsed = vec![
        (
            "src/database.rs".to_string(),
            parent_code.to_string(),
            syn::parse_file(parent_code).unwrap(),
        ),
        (
            "src/database/tests.rs".to_string(),
            child_code.to_string(),
            syn::parse_file(child_code).unwrap(),
        ),
    ];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("src/database/tests.rs"),
        "src test file reached via #[cfg(test)] mod must still be cfg-test: {result:?}"
    );
}

#[test]
fn collect_cfg_test_file_paths_basic() {
    let parent_code = r#"
        #[cfg(test)]
        mod helpers;
    "#;
    let child_code = "pub fn h() {}";
    let parent_ast = syn::parse_file(parent_code).unwrap();
    let child_ast = syn::parse_file(child_code).unwrap();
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
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("src/helpers.rs"),
        "Should detect src/helpers.rs as cfg-test file"
    );
}

// ── Companion-file detection ─────────────────────────────────────

#[test]
fn inner_cfg_test_file_attribute_marks_file_as_cfg_test() {
    // `#![cfg(test)]` as an inner attribute at the top of a file is
    // the Rust-level "this whole file is test-only" signal. rustqual
    // must recognize it on its own — without requiring a parent
    // `#[cfg(test)] mod foo;` elsewhere.
    let code = r#"
        #![cfg(test)]
        pub fn helper() -> u32 { 42 }
    "#;
    let parsed = vec![(
        "src/foo_tests.rs".to_string(),
        code.to_string(),
        syn::parse_file(code).unwrap(),
    )];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("src/foo_tests.rs"),
        "inner `#![cfg(test)]` must tag the file as cfg-test: {result:?}"
    );
}

#[test]
fn path_attribute_on_cfg_test_mod_redirects_to_target_file() {
    // Companion-file pattern common in test-co-location:
    //
    //   // src/foo.rs (production):
    //   #[cfg(test)]
    //   #[path = "foo_tests.rs"]
    //   mod tests;
    //
    // The convention-based resolver would look for src/foo/tests.rs
    // or src/foo/tests/mod.rs — neither exists. The `#[path]` points
    // to the sibling file and must be honored.
    let parent_code = r#"
        #[cfg(test)]
        #[path = "foo_tests.rs"]
        mod tests;
    "#;
    let companion_code = r#"
        pub fn helper() -> u32 { 42 }
    "#;
    let parsed = vec![
        (
            "src/foo.rs".to_string(),
            parent_code.to_string(),
            syn::parse_file(parent_code).unwrap(),
        ),
        (
            "src/foo_tests.rs".to_string(),
            companion_code.to_string(),
            syn::parse_file(companion_code).unwrap(),
        ),
    ];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("src/foo_tests.rs"),
        "`#[path]` on a cfg-test mod must redirect to the target file: {result:?}"
    );
}

#[test]
fn path_attribute_resolves_relative_to_parent_dir() {
    // `#[path]` is relative to the *directory containing the parent
    // file* — mimic the Rust compiler semantics.
    //
    //   src/ingest/code/rust.rs:
    //     #[cfg(test)] #[path = "rust_tests.rs"] mod tests;
    //
    //   src/ingest/code/rust_tests.rs  ← target
    let parent_code = r#"
        #[cfg(test)]
        #[path = "rust_tests.rs"]
        mod tests;
    "#;
    let companion_code = r#"
        pub fn helper() -> u32 { 42 }
    "#;
    let parsed = vec![
        (
            "src/ingest/code/rust.rs".to_string(),
            parent_code.to_string(),
            syn::parse_file(parent_code).unwrap(),
        ),
        (
            "src/ingest/code/rust_tests.rs".to_string(),
            companion_code.to_string(),
            syn::parse_file(companion_code).unwrap(),
        ),
    ];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("src/ingest/code/rust_tests.rs"),
        "relative `#[path]` must resolve against the parent file's directory: {result:?}"
    );
}

#[test]
fn inline_mod_does_not_propagate_cfg_test_to_same_named_external_file() {
    // `propagate_cfg_test_through_plain_mods` only follows EXTERNAL `mod foo;`
    // declarations. An INLINE `mod foo { … }` in a cfg-test file must NOT drag a
    // coincidentally same-named external file into the cfg-test set. (Kills the
    // `is_any_ext_mod(m)` → `true` match-guard mutant, which would resolve
    // inline mods too.)
    let lib = "#[cfg(test)]\nmod c;\npub fn run() {}";
    let c = "mod m { pub fn x() -> u32 { 1 } }"; // INLINE mod m
    let m = "pub fn y() -> u32 { 2 }"; // external file; only reachable as `c::m` if external
    let parsed = vec![
        (
            "pkg/src/lib.rs".to_string(),
            lib.to_string(),
            syn::parse_file(lib).unwrap(),
        ),
        (
            "pkg/src/c.rs".to_string(),
            c.to_string(),
            syn::parse_file(c).unwrap(),
        ),
        (
            "pkg/src/c/m.rs".to_string(),
            m.to_string(),
            syn::parse_file(m).unwrap(),
        ),
    ];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.contains("pkg/src/c.rs"),
        "c.rs is reached via `#[cfg(test)] mod c;` and must be cfg-test: {result:?}"
    );
    assert!(
        !result.contains("pkg/src/c/m.rs"),
        "an INLINE `mod m` must not propagate cfg-test to the external file \
         `c/m.rs`: {result:?}"
    );
}

#[test]
fn a_path_on_an_inline_block_names_its_directory() {
    let files = [
        (
            "src/lib.rs",
            "#[path = \"checks\"] mod a { #[cfg(test)] mod one; } \
             #[path = \".\"] mod b { #[cfg(test)] mod two; }",
        ),
        ("src/checks/one.rs", ""),
        ("src/two.rs", ""),
    ];
    let parse = |(path, code): (&str, &str)| {
        let file = syn::parse_file(code).unwrap();
        (path.to_string(), code.to_string(), file)
    };
    let result = collect_cfg_test_file_paths(&files.map(parse));
    assert!(
        result.contains("src/checks/one.rs") && result.contains("src/two.rs"),
        "{result:?}"
    );
}
