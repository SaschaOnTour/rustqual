//! Stale `qual:api` / `qual:test_helper` detection.
//!
//! Three things can be wrong with a `qual:api`, and each has its own remedy:
//! - it **never applied** — the item cannot be named from outside the crate;
//! - it applied once but is **spent** — production calls the function now;
//! - nothing is wrong — real public API with no in-crate callers (silent).
//!
//! The rule deliberately does not also require the function to be tested.
//! TQ-003 only fires for functions that already have production callers, so
//! for a genuine outside-the-crate entry point the TQ-003 exclusion never
//! applies anyway; requiring "and tested" would only let a spent marker keep
//! hiding a real TQ-003 finding.

pub(super) use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::adapters::analyzers::dry::resolved::Resolved;
use crate::adapters::analyzers::dry::resolved::Verdict;

pub(super) use crate::adapters::shared::declared_function::DeclaredFunction;
pub(super) use crate::adapters::shared::declared_type::{DeclaredType, TypeItemKind};
pub(super) use crate::adapters::shared::marked_declaration::MarkerLines;
use crate::adapters::shared::reachability::compute_external_reach;
pub(super) use crate::adapters::shared::reachability::ExternalReach;
pub(super) use crate::app::stale_markers::MarkerContext;

/// A context without any declarations or markers, to fill in.
pub(super) fn nothing() -> MarkerContext<'static> {
    static NAMES: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
    static LINES: LazyLock<MarkerLines> = LazyLock::new(MarkerLines::new);
    static REACH: LazyLock<ExternalReach> = LazyLock::new(|| reach_of(&[]));
    static RESOLVED: LazyLock<Resolved> = LazyLock::new(Resolved::default);
    MarkerContext {
        declared_fns: &[],
        declared_types: &[],
        declared_fields: &[],
        readers_of: &|_| Verdict::Production,
        prod_calls: &NAMES,
        prod_refs: &NAMES,
        api_lines: &LINES,
        test_helper_lines: &LINES,
        reach: &REACH,
        helper_files: &NAMES,
        resolved: &RESOLVED,
    }
}

/// The function-only form these tests were written against: no declared types,
/// no reference set. Type-aware cases build a `MarkerContext` directly.
pub(super) fn detect_stale_marker_orphans(
    declared: &[DeclaredFunction],
    prod_calls: &HashSet<String>,
    api_lines: &MarkerLines,
    test_helper_lines: &MarkerLines,
    reach: &ExternalReach,
) -> Vec<OrphanSuppression> {
    crate::app::stale_markers::detect_stale_marker_orphans(&MarkerContext {
        declared_fns: declared,
        prod_calls,
        api_lines,
        test_helper_lines,
        reach,
        ..nothing()
    })
}

/// A declared type at `line` carrying the given marker.
pub(super) fn declared_type(name: &str, line: usize, api: bool, helper: bool) -> DeclaredType {
    DeclaredType {
        name: name.to_string(),
        kind: TypeItemKind::Struct,
        file: "src/lib.rs".to_string(),
        line,
        column: 0,
        is_test: false,
        dead_code_exempt: false,
        is_api: api,
        is_test_helper: helper,
    }
}
pub(super) use crate::domain::findings::{MarkerKind, OrphanSuppression};

/// A declared production fn at `line` carrying the given marker.
pub(super) fn declared(name: &str, line: usize, api: bool, helper: bool) -> DeclaredFunction {
    DeclaredFunction {
        name: name.to_string(),
        qualified_name: name.to_string(),
        file: "src/lib.rs".to_string(),
        line,
        is_test: false,
        is_api: api,
        is_test_helper: helper,
        ..Default::default()
    }
}

pub(super) fn names(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Marker lines for `src/lib.rs`.
pub(super) fn marker_lines(lines: &[usize]) -> MarkerLines {
    let mut m = HashMap::new();
    m.insert(
        "src/lib.rs".to_string(),
        lines
            .iter()
            .copied()
            .map(crate::report::test_support::marker_above)
            .collect(),
    );
    m
}

/// Marker lines for one arbitrary file.
pub(super) fn lines_in(file: &str, line: usize) -> MarkerLines {
    let mut m = HashMap::new();
    m.insert(
        file.to_string(),
        vec![crate::report::test_support::marker_above(line)],
    );
    m
}

/// Reachability derived from real sources, so the tests exercise the same
/// derivation production uses.
pub(super) fn reach_of(files: &[(&str, &str)]) -> ExternalReach {
    let parsed: Vec<(String, String, syn::File)> = files
        .iter()
        .map(|(p, s)| {
            (
                p.to_string(),
                s.to_string(),
                syn::parse_file(s).expect("fixture parses"),
            )
        })
        .collect();
    compute_external_reach(
        &parsed,
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(&parsed, None),
    )
}

/// A crate root where every named fn is genuine public API.
pub(super) fn reach_public(fns: &[&str]) -> ExternalReach {
    let src = fns
        .iter()
        .map(|n| format!("pub fn {n}() {{}}"))
        .collect::<Vec<_>>()
        .join("\n");
    reach_of(&[("src/lib.rs", src.as_str())])
}

/// A private `mod guts;` holding `pub fn <name>` — unreachable from outside.
pub(super) fn reach_internal(name: &str) -> ExternalReach {
    let src = format!("pub fn {name}() {{}}");
    reach_of(&[("src/lib.rs", "mod guts;"), ("src/guts.rs", src.as_str())])
}

/// One `qual:api`-marked, externally reachable fn `f` at line 10, marker on 9.
pub(super) fn api_orphans(prod: &[&str]) -> Vec<OrphanSuppression> {
    detect_stale_marker_orphans(
        &[declared("f", 10, true, false)],
        &names(prod),
        &marker_lines(&[9]),
        &HashMap::new(),
        &reach_public(&["f"]),
    )
}

/// One marked fn living in the private `src/guts.rs`.
pub(super) fn internal_orphans(prod: &[&str], api: bool) -> Vec<OrphanSuppression> {
    let mut d = declared("f", 10, api, !api);
    d.file = "src/guts.rs".to_string();
    let lines = lines_in("src/guts.rs", 9);
    let (api_lines, helper_lines) = if api {
        (lines, HashMap::new())
    } else {
        (HashMap::new(), lines)
    };
    detect_stale_marker_orphans(
        &[d],
        &names(prod),
        &api_lines,
        &helper_lines,
        &reach_internal("f"),
    )
}

/// Orphans for one marked fn at line 10 of a crate root where it is public,
/// with its marker (whichever kind it carries) on line 9.
pub(super) fn marked_public_fn_orphans(
    d: DeclaredFunction,
    prod: &[&str],
) -> Vec<OrphanSuppression> {
    let lines = marker_lines(&[9]);
    let (api_lines, helper_lines) = if d.is_api {
        (lines, HashMap::new())
    } else {
        (HashMap::new(), lines)
    };
    let reach = reach_public(&[d.name.as_str()]);
    detect_stale_marker_orphans(&[d], &names(prod), &api_lines, &helper_lines, &reach)
}

/// Orphans for a `qual:api` on the type `Hidden`, which lives in a private
/// module and is referred to by nothing.
pub(super) fn hidden_type_orphans() -> Vec<OrphanSuppression> {
    let reach = reach_of(&[
        ("src/lib.rs", "mod inner;"),
        ("src/inner.rs", "pub struct Hidden;"),
    ]);
    let mut d = declared_type("Hidden", 10, true, false);
    d.file = "src/inner.rs".to_string();
    crate::app::stale_markers::detect_stale_marker_orphans(&MarkerContext {
        declared_types: &[d],
        api_lines: &lines_in("src/inner.rs", 9),
        reach: &reach,
        ..nothing()
    })
}

mod ineffective;
mod types;
mod verdicts;
