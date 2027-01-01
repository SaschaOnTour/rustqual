mod attributes;
mod basics;
mod call_forms;
mod call_through_macros;
mod called_positions;
mod component_contexts;
mod component_names;
mod components;
mod forwarded_positions;
mod indirect_calls;
mod lint_exemptions;
mod macro_bodies;
mod markers;
mod name_resolution;
mod rings;
mod serde_attrs;
mod shared_test_code;
mod test_code;
mod test_scope;
mod unseen_code;
mod use_exposure;
mod value_uses;
mod value_uses_in_macros;

use crate::adapters::analyzers::dry::dead_code::*;
use crate::adapters::analyzers::dry::function_uses::collect_function_uses;
use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::analyzers::dry::use_bindings::collect_declared_names;
use crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths;
use crate::adapters::shared::marked_declaration::MarkerLines;
use crate::config::Config;
use std::collections::HashSet;

fn dead_code_in(
    parsed: &[(String, String, syn::File)],
    api: &MarkerLines,
    test_helper: &MarkerLines,
    cfg_test_files: &HashSet<String>,
) -> Vec<DeadCodeWarning> {
    let workspace =
        crate::adapters::shared::workspace::Workspace::with_tests(parsed, cfg_test_files);

    let usage = Usage::of(parsed, api, test_helper, &workspace);
    detect_dead_code(&usage)
}

fn parse(code: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(code).expect("parse failed");
    vec![("test.rs".to_string(), code.to_string(), syntax)]
}

/// Parse a two-file workspace (`parent` + `child`) into a `parsed` vec.
fn parse2(
    parent_path: &str,
    parent_code: &str,
    child_path: &str,
    child_code: &str,
) -> Vec<(String, String, syn::File)> {
    vec![
        (
            parent_path.to_string(),
            parent_code.to_string(),
            syn::parse_file(parent_code).expect("parse parent"),
        ),
        (
            child_path.to_string(),
            child_code.to_string(),
            syn::parse_file(child_code).expect("parse child"),
        ),
    ]
}

/// `(production_calls, test_calls)` collected from `code` (single file).
fn collected_calls(code: &str) -> (HashSet<String>, HashSet<String>) {
    let parsed = parse(code);
    let cfg_test_files = collect_cfg_test_file_paths(&parsed);
    let names = collect_declared_names(
        &parsed,
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(&parsed, None),
    )
    .into();
    let calls = collect_function_uses(&parsed, &cfg_test_files, &HashSet::new(), &names).calls;
    (calls.refs.production, calls.refs.tests)
}

/// Run dead-code detection over `parsed` with the default config and no
/// api/test-helper line markers.
fn dead_code_warnings(parsed: &[(String, String, syn::File)]) -> Vec<DeadCodeWarning> {
    let cfg_test_files = collect_cfg_test_file_paths(parsed);
    dead_code_in(
        parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &cfg_test_files,
    )
}

/// Run dead-code detection over `code` with no markers and no file classified
/// as test code — only inline `#[cfg(test)]` scopes count as tests.
fn detect_unmarked(code: &str) -> Vec<DeadCodeWarning> {
    detect_marked(code, &[], &[], &HashSet::new())
}

/// Run dead-code detection over `code` with `qual:api` and `qual:test_helper`
/// markers on the given lines.
fn detect_marked(
    code: &str,
    api_lines: &[usize],
    test_helper_lines: &[usize],
    cfg_test_files: &HashSet<String>,
) -> Vec<DeadCodeWarning> {
    let markers = |lines: &[usize]| {
        std::collections::HashMap::from([(
            "test.rs".to_string(),
            lines
                .iter()
                .copied()
                .map(crate::report::test_support::marker_above)
                .collect(),
        )])
    };
    dead_code_in(
        &parse(code),
        &markers(api_lines),
        &markers(test_helper_lines),
        cfg_test_files,
    )
}

/// The names of the functions reported with verdict `kind`.
fn names_of_kind(warnings: &[DeadCodeWarning], kind: DeadCodeKind) -> Vec<&str> {
    warnings
        .iter()
        .filter(|w| w.kind == kind)
        .map(|w| w.function_name())
        .collect()
}

/// A dead function's bare name, which is what these tests ask about.
trait BareName {
    fn function_name(&self) -> &str;
}

impl BareName for DeadCodeWarning {
    fn function_name(&self) -> &str {
        let qualified = self.qualified_name.as_str();
        qualified.rsplit("::").next().unwrap_or(qualified)
    }
}
