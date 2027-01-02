//! What keeps a type alive.
//!
//! The model is deliberately coarse — every name occurrence counts, the same
//! grain the call graph uses (last path segment). Over-collecting only ever
//! suppresses a finding; under-collecting invents one, and telling someone to
//! delete a type that is in use is the expensive mistake.

mod format_and_docs;
mod occurrences;
mod test_scoping;
mod use_bindings;

use std::collections::HashSet;

use crate::adapters::analyzers::dry::type_references::collect_reference_graph;
use crate::adapters::analyzers::dry::use_bindings::collect_declared_names;

/// `(production, test)` reference sets for one file at `path`, with `path`
/// itself optionally counted as a test file.
fn split_refs(path: &str, code: &str, test_files: &[&str]) -> (HashSet<String>, HashSet<String>) {
    let syntax = syn::parse_file(code).expect("fixture must parse");
    let parsed = vec![(path.to_string(), code.to_string(), syntax)];
    let cfg_test: HashSet<String> = test_files.iter().map(|f| f.to_string()).collect();
    let names = collect_declared_names(
        &parsed,
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(&parsed, None),
    )
    .into();
    let mut graph = collect_reference_graph(&parsed, &cfg_test, &names);
    graph.widen();
    let all = graph.flatten();
    (all.production, all.tests)
}

fn refs(code: &str) -> HashSet<String> {
    split_refs("src/lib.rs", code, &[]).0
}
