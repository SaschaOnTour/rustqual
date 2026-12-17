//! Unit tests for the Layer Rule.
//!
//! Covers the four axes the rule has to get right:
//!   1. Layer assignment by path glob (incl. `reexport_points` bypass).
//!   2. Import resolution (`crate::...`, `std/core/alloc`, `self`, external).
//!   3. Rank comparison (inner can import from inner; outer-from-inner is
//!      fine; inner-from-outer is a violation).
//!   4. `unmatched_behavior` = composition_root vs strict_error.

pub(super) use crate::adapters::analyzers::architecture::layer_rule::{
    check_layer_rule, LayerDefinitions, LayerRuleInput, UnmatchedBehavior,
};
pub(super) use crate::adapters::analyzers::architecture::{MatchLocation, ViolationKind};
pub(super) use globset::{Glob, GlobMatcher, GlobSet, GlobSetBuilder};
pub(super) use std::collections::HashMap;

// ── helpers ────────────────────────────────────────────────────────────

pub(super) fn glob_set(patterns: &[&str]) -> GlobSet {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        b.add(Glob::new(p).expect("valid glob"));
    }
    b.build().expect("valid glob set")
}

pub(super) fn glob_matcher(pattern: &str) -> GlobMatcher {
    Glob::new(pattern).expect("valid glob").compile_matcher()
}

pub(super) fn default_layers() -> LayerDefinitions {
    LayerDefinitions::new(
        vec![
            "domain".to_string(),
            "port".to_string(),
            "application".to_string(),
            "adapter".to_string(),
        ],
        vec![
            ("domain".to_string(), glob_set(&["src/domain/**"])),
            ("port".to_string(), glob_set(&["src/ports/**"])),
            ("application".to_string(), glob_set(&["src/app/**"])),
            ("adapter".to_string(), glob_set(&["src/adapters/**"])),
        ],
    )
}

pub(super) fn parse_file(src: &str) -> syn::File {
    syn::parse_str(src).expect("test fixture must parse")
}

pub(super) struct Fixture {
    parsed: Vec<(String, syn::File)>,
}

impl Fixture {
    pub(super) fn new(files: &[(&str, &str)]) -> Self {
        let parsed = files
            .iter()
            .map(|(p, s)| (p.to_string(), parse_file(s)))
            .collect();
        Self { parsed }
    }

    pub(super) fn refs(&self) -> Vec<(String, &syn::File)> {
        self.parsed.iter().map(|(p, f)| (p.clone(), f)).collect()
    }
}

/// External-crate layer mappings for a layer-rule test run (exact + glob).
pub(super) struct Externals<'a> {
    exact: &'a HashMap<String, String>,
    glob: &'a [(GlobMatcher, String)],
}

pub(super) fn run(
    fixture: &Fixture,
    layers: &LayerDefinitions,
    reexport: &GlobSet,
    unmatched: UnmatchedBehavior,
    externals: Externals,
) -> Vec<MatchLocation> {
    let refs = fixture.refs();
    check_layer_rule(
        &refs,
        &LayerRuleInput {
            layers,
            reexport_points: reexport,
            unmatched_behavior: unmatched,
            external_exact: externals.exact,
            external_glob: externals.glob,
        },
    )
}

/// Run with the default layers and no external-crate mappings.
pub(super) fn run_with(
    fixture: &Fixture,
    reexport: &[&str],
    unmatched: UnmatchedBehavior,
) -> Vec<MatchLocation> {
    run(
        fixture,
        &default_layers(),
        &glob_set(reexport),
        unmatched,
        Externals {
            exact: &HashMap::new(),
            glob: &[],
        },
    )
}

/// Run with the default layers and the given external-crate mappings.
pub(super) fn run_externals(fixture: &Fixture, externals: Externals) -> Vec<MatchLocation> {
    run(
        fixture,
        &default_layers(),
        &glob_set(&[]),
        UnmatchedBehavior::CompositionRoot,
        externals,
    )
}

pub(super) fn run_simple(fixture: &Fixture) -> Vec<MatchLocation> {
    run_with(fixture, &[], UnmatchedBehavior::CompositionRoot)
}

/// Assert `hits` holds exactly one layer violation `from` → `to`, caused by
/// an import whose path starts with `imported_prefix`.
pub(super) fn assert_one_layer_violation(
    hits: &[MatchLocation],
    from: &str,
    to: &str,
    imported_prefix: &str,
) {
    assert_eq!(hits.len(), 1, "{hits:?}");
    match &hits[0].kind {
        ViolationKind::LayerViolation {
            from_layer,
            to_layer,
            imported_path,
        } => {
            assert_eq!(from_layer, from);
            assert_eq!(to_layer, to);
            assert!(
                imported_path.starts_with(imported_prefix),
                "imported_path = {imported_path:?}"
            );
        }
        other => panic!("unexpected kind: {other:?}"),
    }
}

mod external_crates;
mod layer_ranks;
mod reexports_and_unmatched;
