//! Tests for `app::pipeline` and the collection / suppression / counting steps
//! around it, split by topic. Helpers used by more than one sub-module live here.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::DryFindingKind;
use crate::report::AnalysisResult;

mod absent_code;
mod alias_markers;
mod call_forms;
mod call_graph;
mod call_kinds;
mod call_limits;
mod call_resolution;
mod cargo_declared;
mod cargo_links;
mod cargo_targets;
mod components;
mod coupling;
mod coverage_warnings;
mod dry_marker_columns;
mod duplicate_markers;
mod entry_points;
mod file_collection;
mod finding_count;
mod fixed_values;
mod function_kinds;
mod helper_paths;
mod helper_uses;
mod implicit_reach;
mod indexed_test_code;
mod iosp_marker;
mod lint_levels;
mod local_scopes;
mod local_test_reach;
mod macro_bodies_and_markers;
mod marker_windows;
mod markers_in_test_files;
mod measured_pins;
mod measured_values;
mod module_heads;
mod module_tree;
mod mounts;
mod nearly_full;
mod nested_functions;
mod nested_in_methods;
mod nested_scopes;
mod own_macro_reach;
mod recursive_rings;
mod resolved_names;
mod ring_markers;
mod run_analysis;
mod suppression_collection;
mod suppression_counting;
mod symbol_patterns;
mod test_attribute_builds;
mod test_macro_uses;
mod test_only_scopes;
mod test_reach;
mod test_roots;
mod test_starts;
mod tests_without_sut;
mod topicless_names;
mod underscore_markers;
mod unread_fields;
mod value_uses;
mod value_uses_and_markers;

fn test_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("rustqual_test_")
        .tempdir()
        .unwrap()
}

/// Run the analysis, under the default config, over `code` as the only file.
pub(super) fn analysed_as(path: &str, code: &str) -> AnalysisResult {
    analysed_files(&[(path, code)])
}

pub(super) fn analysed_files(files: &[(&str, &str)]) -> AnalysisResult {
    run_analysis(parsed(files), &Config::default())
}

/// The functions of `files` that are IOSP violations, by qualified name.
pub(super) fn violations_in(files: &[(&str, &str)]) -> Vec<String> {
    let result = analysed_files(files);
    use crate::adapters::analyzers::iosp::Classification;
    let violation = |c: &Classification| matches!(c, Classification::Violation { .. });
    let mut found: Vec<String> = result
        .results
        .iter()
        .filter(|f| violation(&f.classification))
        .map(|f| f.qualified_name.clone())
        .collect();
    found.sort();
    found
}

/// The places the function `name` of `code` (as `src/lib.rs`) has edges to
/// in the call graph.
pub(super) fn callees_of(code: &str, name: &str) -> Vec<crate::domain::FunctionPlace> {
    let result = analysed_files(&[("src/lib.rs", code)]);
    let caller = result.results.iter().find(|f| f.qualified_name == name);
    let caller = caller.unwrap_or_else(|| panic!("no function {name}"));
    let mut places = caller.callees.clone();
    places.sort_by_key(|p| (p.line, p.column));
    places.dedup();
    places
}

/// `files`, parsed as the analysis takes them.
pub(super) fn parsed(files: &[(&str, &str)]) -> Vec<(String, String, syn::File)> {
    let parse = |(path, code): &(&str, &str)| {
        let syntax = syn::parse_file(code).unwrap();
        (path.to_string(), code.to_string(), syntax)
    };
    files.iter().map(parse).collect()
}

/// The open findings of `code` under `config`, each as its rule and what names
/// its function (the function for SRP, the message for the others), then the
/// stale markers with their line.
pub(super) fn open_findings(code: &str, config: crate::config::Config) -> Vec<(String, String)> {
    let findings =
        crate::app::pipeline::run_analysis(parsed(&[("src/lib.rs", code)]), &config).findings;
    let with_message = |c: &crate::domain::Finding| {
        (!c.suppressed).then(|| (c.rule_id.clone(), c.message.clone()))
    };
    let complexity = findings
        .complexity
        .iter()
        .filter_map(|f| with_message(&f.common));
    let iosp = findings.iosp.iter().filter_map(|f| with_message(&f.common));
    let dry = findings.dry.iter().filter_map(|f| with_message(&f.common));
    let srp = findings.srp.iter().filter(|f| !f.common.suppressed);
    let srp = srp.map(|f| {
        (
            f.common.rule_id.clone(),
            f.function.clone().unwrap_or_default(),
        )
    });
    let orphans = findings.orphan_suppressions.iter();
    let orphans = orphans.map(|o| ("orphan".to_string(), o.line.to_string()));
    let named = complexity.chain(iosp).chain(dry).chain(srp);
    named.chain(orphans).collect()
}

/// The number of dead functions and types in `code`, and the number of markers
/// reported as silencing nothing.
pub(super) fn dead_and_stale(code: &str) -> (usize, usize) {
    let result = analysed_as("src/lib.rs", code);
    let is_dead = |kind: &DryFindingKind| {
        matches!(
            kind,
            DryFindingKind::DeadCodeUncalled
                | DryFindingKind::DeadCodeTestOnly
                | DryFindingKind::DeadTypeUnused
                | DryFindingKind::DeadTypeTestOnly
        )
    };
    let dead = result.findings.dry.iter().filter(|f| is_dead(&f.kind));
    (dead.count(), result.findings.orphan_suppressions.len())
}
