mod binding_scope;
mod callees;
mod exact;
mod grouping;

use crate::adapters::analyzers::dry::functions::*;
use crate::adapters::analyzers::dry::FunctionHashEntry;
use crate::config::sections::DuplicatesConfig;

fn duplicates(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
) -> Vec<DuplicateGroup> {
    detect_duplicates(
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

/// Detect duplicates across the given `(path, code)` files at the low test
/// thresholds.
fn duplicates_in(files: &[(&str, &str)]) -> Vec<DuplicateGroup> {
    duplicates(&parse_multi(files), &low_threshold_config())
}

const TEST_MIN_TOKENS: usize = 3;

fn low_threshold_config() -> DuplicatesConfig {
    DuplicatesConfig {
        min_tokens: TEST_MIN_TOKENS,
        min_lines: 1,
        ..DuplicatesConfig::default()
    }
}
