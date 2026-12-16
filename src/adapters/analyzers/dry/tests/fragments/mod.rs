mod groups;
mod shared_by_many;
mod windows;

use crate::adapters::analyzers::dry::fragments::*;
use crate::config::sections::DuplicatesConfig;

fn fragments(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
) -> Vec<FragmentGroup> {
    detect_fragments(
        parsed,
        config,
        &crate::adapters::analyzers::dry::token_threshold::TestCode::default(),
    )
}

fn parse(code: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(code).expect("parse failed");
    vec![("test.rs".to_string(), code.to_string(), syntax)]
}

fn parse_multi(files: &[(&str, &str)]) -> Vec<(String, String, syn::File)> {
    files
        .iter()
        .map(|(name, code)| {
            let syntax = syn::parse_file(code).expect("parse failed");
            (name.to_string(), code.to_string(), syntax)
        })
        .collect()
}

/// Detect fragments across the given `(path, code)` files.
fn fragments_in(files: &[(&str, &str)], config: &DuplicatesConfig) -> Vec<FragmentGroup> {
    fragments(&parse_multi(files), config)
}

#[track_caller]
fn assert_no_fragments(files: &[(&str, &str)], config: &DuplicatesConfig, why: &str) {
    let groups = fragments_in(files, config);
    assert!(groups.is_empty(), "{why}: {groups:?}");
}

const TEST_MIN_TOKENS: usize = 3;
const TEST_MIN_STATEMENTS: usize = 3;

fn low_threshold_config() -> DuplicatesConfig {
    DuplicatesConfig {
        min_tokens: TEST_MIN_TOKENS,
        min_lines: 1,
        min_statements: TEST_MIN_STATEMENTS,
        ..DuplicatesConfig::default()
    }
}
