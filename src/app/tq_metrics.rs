use crate::adapters::analyzers::dry::body_uses::{
    test_function_node, BODY, TEST_CODE, TEST_FUNCTION,
};
use crate::adapters::analyzers::dry::call_kinds::keyed;
use crate::adapters::analyzers::dry::call_rings::CallRings;
use crate::adapters::analyzers::dry::dead_code::is_excused_unmarked;
use crate::adapters::analyzers::dry::dead_types::refs_beyond_rings;
use crate::adapters::analyzers::dry::unread_fields::{certain_readers, unique_names};
use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::config::Config;
use crate::findings::Suppression;
use crate::report::Summary;
use std::collections::HashSet;

/// Compute test quality analysis if enabled, plus the `qual:api` /
/// `qual:test_helper` markers that have gone stale. Both come from one pass
/// because the staleness rule needs what TQ reads too — the marked
/// declarations and what production uses. With TQ disabled only a marker
/// that stands twice is reported (silence, never a false "delete me").
/// Integration: the pass, if the config asks for it.
pub(super) fn compute_tq(
    usage: &Usage<'_>,
    config: &Config,
    all_results: &[FunctionAnalysis],
    dead_code: &[crate::adapters::analyzers::dry::dead_code::DeadCodeWarning],
) -> (
    Option<crate::adapters::analyzers::tq::TqAnalysis>,
    Vec<crate::domain::findings::OrphanSuppression>,
) {
    let analyze = || analyze_tq(usage, config, all_results, dead_code);
    let (analysis, stale) = config.test_quality.enabled.then(analyze).unzip();
    let twice = || duplicates_only(detect_stale_markers(usage));
    (analysis, stale.unwrap_or_else(twice))
}

/// A marker that stands twice is one too many whatever the checks say.
/// Operation: filter.
fn duplicates_only(
    mut found: Vec<crate::domain::findings::OrphanSuppression>,
) -> Vec<crate::domain::findings::OrphanSuppression> {
    found.retain(|o| o.kind == crate::domain::findings::OrphanKind::Duplicate);
    found
}

/// The TQ analysis and the stale markers.
/// Integration: the context, then both checks.
fn analyze_tq(
    usage: &Usage<'_>,
    config: &Config,
    all_results: &[FunctionAnalysis],
    dead_code: &[crate::adapters::analyzers::dry::dead_code::DeadCodeWarning],
) -> (
    crate::adapters::analyzers::tq::TqAnalysis,
    Vec<crate::domain::findings::OrphanSuppression>,
) {
    let parsed = usage.parsed;
    let scope_refs: Vec<(&str, &syn::File)> = parsed
        .iter()
        .map(|(path, _, file)| (path.as_str(), file))
        .collect();
    let scope = crate::adapters::shared::project_scope::ProjectScope::from_files(&scope_refs);
    let uses = usage.used_functions();
    // "Production calls it, no test does": on the test side an extra name can
    // only silence a finding, so everything counts: a test calling `w()` after
    // `use work as w`, or running `work` through a table, tests it.
    // Each under its key: a test of the free `q` tests no method `q` (#91).
    let mut test_calls = keyed(&uses.reached_by_tests, &uses.test_kinds);
    test_calls.insert(TEST_CODE.to_string());
    // A function of test code that is no test starts the search too, where
    // nothing calls it (a root the harness or a macro may run) and DRY-002
    // does not report it dead; one with a caller is reached through it.
    let dead: HashSet<String> = dead_code
        .iter()
        .map(|w| test_function_node(&w.file, (w.line, w.column)))
        .collect();
    let entries: HashSet<String> = usage
        .functions()
        .iter()
        .filter(|f| f.is_test && (f.is_test_entry || f.is_trait_impl || f.is_main))
        .map(|f| test_function_node(&f.file, (f.line, f.column)))
        .collect();
    test_calls.extend(test_code_starts(&uses.call_graph, &dead, &entries));
    let ctx = crate::adapters::analyzers::tq::TqContext {
        parsed,
        scope: &scope,
        config,
        declared_fns: usage.functions(),
        prod_calls: &uses.called_keys,
        test_calls: &test_calls,
        test_uses: &uses.tests,
        call_graph: &uses.call_graph,
        all_results,
        dead_code,
        coverage: config.coverage.as_deref(),
    };
    let analysis = crate::adapters::analyzers::tq::analyze_test_quality(&ctx);
    (analysis, detect_stale_markers(usage))
}

/// The functions of test code that start TQ-003's search: each entry (an
/// attribute may run it, a trait's caller is not seen, the `main` of a test
/// target without the harness), and each other one
/// no body but its own leads to, unless it is `dead`.
/// Operation: the owners of those bodies, one pass over the uses, a filter.
fn test_code_starts(
    graph: &crate::adapters::analyzers::dry::body_uses::CallGraph,
    dead: &HashSet<String>,
    entries: &HashSet<String>,
) -> Vec<String> {
    let starts = graph
        .iter()
        .filter(|(node, _)| node.starts_with(TEST_FUNCTION));
    let test_bodies: HashSet<&str> = starts
        .clone()
        .flat_map(|(_, bodies)| bodies.iter().map(String::as_str))
        .collect();
    // The names that own the body of a function of test code.
    let mut owning: std::collections::HashMap<&str, Vec<&str>> = std::collections::HashMap::new();
    for (name, bodies) in graph.iter().filter(|(node, _)| !node.starts_with(BODY)) {
        let own = bodies.iter().map(String::as_str);
        let own: Vec<&str> = own.filter(|body| test_bodies.contains(body)).collect();
        if !own.is_empty() {
            owning.insert(name.as_str(), own);
        }
    }
    // Those bodies another body leads to, through a name that owns them.
    let mut called: HashSet<&str> = HashSet::new();
    for (body, uses) in graph.iter().filter(|(node, _)| node.starts_with(BODY)) {
        let reached = uses.iter().filter_map(|used| owning.get(used.as_str()));
        called.extend(reached.flatten().filter(|other| *other != body));
    }
    let starts = starts.filter(|(node, bodies)| {
        let uncalled = !bodies.iter().any(|body| called.contains(body.as_str()));
        entries.contains(*node) || (uncalled && !dead.contains(*node))
    });
    starts.map(|(node, _)| node.clone()).collect()
}

/// The `qual:api` / `qual:test_helper` markers that have gone stale. One on a
/// function or a type only its own ring uses is not.
/// Integration: what production uses beyond the rings, then the check itself.
fn detect_stale_markers(usage: &Usage<'_>) -> Vec<crate::domain::findings::OrphanSuppression> {
    let (declared_fns, declared_types) = (usage.functions(), usage.types());
    let unmarked = |d: &DeclaredFunction| !is_excused_unmarked(d);
    let rings = CallRings::among(usage, unmarked);
    let prod_uses = rings.beyond(usage.used_functions().certain.clone());
    let names = unique_names(usage.fields());
    let prod_refs = refs_beyond_rings(usage.used_types(), declared_types);
    crate::app::stale_markers::detect_stale_marker_orphans(
        &crate::app::stale_markers::MarkerContext {
            declared_fns,
            declared_types,
            declared_fields: usage.fields(),
            readers_of: &|field| certain_readers(usage, &names, field),
            prod_calls: &prod_uses,
            prod_refs: &prod_refs,
            api_lines: usage.api,
            test_helper_lines: usage.test_helper,
            reach: usage.reach(),
            helper_files: usage.helper_files(),
            resolved: usage.resolved(),
        },
    )
}

/// Mark TQ warnings as suppressed based on `// qual:allow(test_quality[, kind])`
/// comments. Each marker silences the kind it names (`no_assertion` / `no_sut` / `untested` / `uncovered` / `untested_logic`).
/// Operation: iteration + per-kind suppression check via closures.
pub(super) fn mark_tq_suppressions(
    tq: Option<&mut crate::adapters::analyzers::tq::TqAnalysis>,
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    let Some(tq) = tq else { return };
    let tq_dim = crate::domain::Dimension::TestQuality;
    // Window width shared with the orphan detector, see
    // `app::suppression_windows::TQ`.
    let window = super::suppression_windows::TQ;
    tq.warnings.iter_mut().for_each(|w| {
        if let Some(sups) = suppression_lines.get(&w.file) {
            let target = tq_target_name(&w.kind);
            w.suppressed = sups.iter().any(|sup| {
                let in_window = sup.spot.reaches(w.line, Some(w.column), window);
                in_window && sup.suppresses(tq_dim, target, None)
            });
        }
    });
}

/// The `allow(test_quality, <target>)` name for a TQ warning kind.
/// Operation: enum dispatch, no own calls.
fn tq_target_name(kind: &crate::adapters::analyzers::tq::TqWarningKind) -> &'static str {
    use crate::adapters::analyzers::tq::TqWarningKind as K;
    match kind {
        K::NoAssertion => "no_assertion",
        K::NoSut => "no_sut",
        K::Untested { .. } => "untested",
        K::Uncovered => "uncovered",
        K::UntestedLogic { .. } => "untested_logic",
    }
}

/// Count TQ warnings and update summary, excluding suppressed entries.
/// Operation: iteration + conditional counting, no own calls.
pub(super) fn count_tq_warnings(
    tq: Option<&crate::adapters::analyzers::tq::TqAnalysis>,
    summary: &mut Summary,
) {
    let Some(tq) = tq else { return };
    tq.warnings
        .iter()
        .filter(|w| !w.suppressed)
        .for_each(|w| match &w.kind {
            crate::adapters::analyzers::tq::TqWarningKind::NoAssertion => {
                summary.tq_no_assertion_warnings += 1
            }
            crate::adapters::analyzers::tq::TqWarningKind::NoSut => summary.tq_no_sut_warnings += 1,
            crate::adapters::analyzers::tq::TqWarningKind::Untested { measured } => {
                summary.tq_untested_warnings += 1;
                // Counted here rather than derived later: only the warning knows
                // whether the report covered *this* function, and the coverage
                // mode every format prints is exactly "did any finding have to
                // fall back to the call graph".
                summary.tq_untested_call_graph_only += usize::from(!measured);
            }
            crate::adapters::analyzers::tq::TqWarningKind::Uncovered => {
                summary.tq_uncovered_warnings += 1
            }
            crate::adapters::analyzers::tq::TqWarningKind::UntestedLogic { .. } => {
                summary.tq_untested_logic_warnings += 1;
            }
        });
}
