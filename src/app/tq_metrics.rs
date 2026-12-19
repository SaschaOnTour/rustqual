use crate::adapters::analyzers::dry::body_uses::TEST_CODE;
use crate::adapters::analyzers::dry::call_rings::CallRings;
use crate::adapters::analyzers::dry::dead_code::is_excused_unmarked;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::config::Config;
use crate::findings::Suppression;
use crate::report::Summary;

/// Compute test quality analysis if enabled, plus the `qual:api` /
/// `qual:test_helper` markers that have gone stale. Both come from one pass
/// because the staleness rule needs exactly what TQ already built — the
/// marked declarations and the production call set — and recomputing them
/// would mean a second walk over every file. With TQ disabled the pass does
/// not run, so no marker is reported (silence, never a false "delete me").
/// Operation: conditional check + data collection + module-qualified call.
pub(super) fn compute_tq(
    parsed: &[(String, String, syn::File)],
    config: &Config,
    all_results: &[FunctionAnalysis],
    dead_code: &[crate::adapters::analyzers::dry::dead_code::DeadCodeWarning],
    annotation_lines: &super::metrics::AnnotationLines<'_>,
) -> (
    Option<crate::adapters::analyzers::tq::TqAnalysis>,
    Vec<crate::domain::findings::OrphanSuppression>,
) {
    if !config.test_quality.enabled {
        return (None, Vec::new());
    }
    let scope_refs: Vec<(&str, &syn::File)> = parsed
        .iter()
        .map(|(path, _, file)| (path.as_str(), file))
        .collect();
    let scope = crate::adapters::shared::project_scope::ProjectScope::from_files(&scope_refs);
    let cfg_test_files =
        crate::adapters::analyzers::dry::dead_code::collect_cfg_test_file_paths(parsed);
    let declared_fns = crate::adapters::analyzers::dry::dead_code::marked_functions(
        parsed,
        annotation_lines.api,
        annotation_lines.test_helper,
        &cfg_test_files,
    );
    let mut uses =
        crate::adapters::analyzers::dry::dead_code::collect_function_uses(parsed, &cfg_test_files);
    // "Production calls it, no test does": on the production side an extra name
    // invents a finding, so only literal calls count — no value use, no alias
    // implication, nothing a macro may merely spell. On the test side an extra
    // name can only silence one, so everything counts: a test calling `w()`
    // after `use work as w`, or running `work` through a table, tests it.
    let prod_calls = uses.calls.refs.production.clone();
    let prod_uses = uses.certain_in_production();
    let (call_graph, test_uses) = uses.by_body();
    let graph = std::mem::take(&mut uses.graph);
    let used = uses.any();
    // A marker on a function only its own ring calls is not spent.
    let rings = CallRings::among(graph, &used, &declared_fns, parsed, |d| {
        !is_excused_unmarked(d)
    });
    let prod_uses = rings.beyond(prod_uses);
    let mut test_calls = used.tests;
    test_calls.insert(TEST_CODE.to_string());
    let coverage_path = config
        .test_quality
        .coverage_file
        .as_ref()
        .map(std::path::Path::new);
    let ctx = crate::adapters::analyzers::tq::TqContext {
        parsed,
        scope: &scope,
        config,
        declared_fns: &declared_fns,
        prod_calls: &prod_calls,
        test_calls: &test_calls,
        test_uses: &test_uses,
        call_graph: &call_graph,
        all_results,
        dead_code,
        coverage_path,
    };
    let analysis = crate::adapters::analyzers::tq::analyze_test_quality(&ctx);
    let stale = detect_stale_markers(parsed, annotation_lines, &declared_fns, &prod_uses);
    (Some(analysis), stale)
}

/// The `qual:api` / `qual:test_helper` markers that have gone stale.
/// Integration: type collection + marking + the check itself.
fn detect_stale_markers(
    parsed: &[(String, String, syn::File)],
    annotation_lines: &super::metrics::AnnotationLines<'_>,
    declared_fns: &[crate::adapters::shared::declared_function::DeclaredFunction],
    prod_uses: &std::collections::HashSet<String>,
) -> Vec<crate::domain::findings::OrphanSuppression> {
    use crate::adapters::shared::marked_declaration::mark_annotated;
    let cfg_test_files =
        crate::adapters::analyzers::dry::dead_code::collect_cfg_test_file_paths(parsed);
    let mut declared_types =
        crate::adapters::analyzers::dry::collect_declared_types(parsed, &cfg_test_files);
    mark_annotated(&mut declared_types, annotation_lines.api, |d| {
        d.is_api = true
    });
    mark_annotated(&mut declared_types, annotation_lines.test_helper, |d| {
        d.is_test_helper = true
    });
    let graph = crate::adapters::analyzers::dry::collect_reference_graph(parsed, &cfg_test_files);
    let prod_refs =
        crate::adapters::analyzers::dry::dead_types::refs_beyond_rings(graph, &declared_types);
    let reach = crate::adapters::shared::reachability::compute_external_reach(parsed);
    crate::app::stale_markers::detect_stale_marker_orphans(
        &crate::app::stale_markers::MarkerContext {
            declared_fns,
            declared_types: &declared_types,
            prod_calls: prod_uses,
            prod_refs: &prod_refs,
            api_lines: annotation_lines.api,
            test_helper_lines: annotation_lines.test_helper,
            reach: &reach,
        },
    )
}

/// Mark TQ warnings as suppressed based on `// qual:allow(test_quality[, kind])`
/// comments. A blanket allow silences every TQ kind; a targeted form silences
/// one (`no_assertion` / `no_sut` / `untested` / `uncovered` / `untested_logic`).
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
                let in_window = sup.spot.reaches(w.line, window);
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
