use super::architecture::collect_architecture_findings;
use super::secondary::{run_secondary_analysis, SecondaryContext, SecondaryResults};
use crate::adapters::shared::crate_roots::CrateRoots;
use crate::adapters::shared::workspace::Workspace;

use crate::adapters::source::filesystem::{collect_filtered_files, read_and_parse_files};
use crate::adapters::source::markers;

use std::path::Path;

use crate::adapters::analyzers::iosp::{Analyzer, FunctionAnalysis};
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;
use crate::report::{AnalysisResult, Summary};

use super::warnings::{
    apply_complexity_warnings, apply_extended_warnings, apply_file_suppressions,
    check_suppression_ratio, count_all_suppressions, exclude_test_violations,
};

/// Bundle returned by the primary IOSP + complexity pass.
struct PrimaryResults {
    all_results: Vec<FunctionAnalysis>,
    summary: Summary,
    suppression_lines: std::collections::HashMap<String, Vec<crate::findings::Suppression>>,
}

/// Run the primary (IOSP + complexity) analysis pass.
/// Integration: delegates scope build, per-file analyze, reclassification, warnings.
fn run_primary_analysis(
    parsed: &[(String, String, syn::File)],
    config: &Config,
    workspace: &Workspace,
) -> PrimaryResults {
    let scope_refs: Vec<(&str, &syn::File)> = parsed
        .iter()
        .map(|(path, _, file)| (path.as_str(), file))
        .collect();
    let scope = ProjectScope::from_files(&scope_refs);
    let suppression_lines = markers::collect_suppression_lines(parsed);
    let analyzer = Analyzer::new(config, &scope).with_cfg_test_files(&workspace.cfg_test_files);
    let mut all_results: Vec<_> = parsed
        .iter()
        .flat_map(|(path, _, syntax)| {
            let file_suppressions = suppression_lines.get(path);
            analyzer
                .analyze_file(syntax, path)
                .into_iter()
                .map(move |mut fa| {
                    if let Some(suppressions) = file_suppressions {
                        apply_file_suppressions(&mut fa, suppressions);
                    }
                    fa
                })
        })
        .collect();
    exclude_test_violations(&mut all_results);
    let recursive_lines = markers::collect_recursive_lines(parsed);
    let modules = crate::adapters::shared::reachability::module_places(parsed, &workspace.roots);
    let mut calls = super::call_targets::CallTargets::of(&all_results, &modules);
    super::recursion::apply_recursive_annotations(&mut all_results, &recursive_lines, &mut calls);
    super::leaf_reclassification::apply_leaf_reclassification(&mut all_results, &calls);
    super::call_targets::record_callees(&mut all_results, &calls);
    let mut summary = Summary::from_results(&all_results);
    apply_complexity_warnings(&mut all_results, config, &mut summary, &suppression_lines);
    let unsafe_allow_lines = markers::collect_unsafe_allow_lines(parsed);
    apply_extended_warnings(
        &mut all_results,
        config,
        &mut summary,
        &unsafe_allow_lines,
        &suppression_lines,
    );
    PrimaryResults {
        all_results,
        summary,
        suppression_lines,
    }
}

/// Run analysis and apply suppressions, returning all analysis results.
/// Integration: orchestrates primary + secondary + architecture passes.
pub(crate) fn run_analysis(
    mut parsed: Vec<(String, String, syn::File)>,
    config: &Config,
) -> AnalysisResult {
    // Surface test fns hidden in test-macro bodies (`proptest!`,
    // `quickcheck!`) before any dimension runs, so every pass — including
    // cfg-test classification below — sees them as ordinary `#[test]` fns.
    crate::adapters::shared::macro_expansion::expand_test_macros(&mut parsed);
    // What no build has is gone for every dimension, as rustc strips it.
    // The crate targets, from `cargo metadata` where it answered.
    let roots = CrateRoots::of_parsed(&parsed, config.cargo.as_deref());
    let absent = crate::adapters::shared::cfg_prune::prune_absent_code(&mut parsed, &roots);
    let parsed = parsed.as_slice();
    // Compute once and thread through every pass — IOSP uses it to mark
    // in-cfg-test functions as test code; DRY dead-code uses it to split
    // prod vs test calls.
    let cfg_test_files = crate::adapters::shared::cfg_test_files::cfg_test_files(parsed, &roots);
    let workspace = Workspace {
        roots,
        cfg_test_files,
        absent,
    };
    let PrimaryResults {
        mut all_results,
        mut summary,
        suppression_lines,
    } = run_primary_analysis(parsed, config, &workspace);
    let secondary_ctx = SecondaryContext {
        parsed,
        config,
        all_results: &all_results,
        suppression_lines: &suppression_lines,
        workspace: &workspace,
    };
    let mut secondary = run_secondary_analysis(&secondary_ctx, &mut summary);
    let architecture_findings =
        collect_architecture_findings(parsed, config, &suppression_lines, &mut summary);
    finalize_summary(
        &mut summary,
        config,
        &suppression_lines,
        parsed,
        secondary.tq.as_ref(),
    );
    // Taken before `secondary` is moved into the result: stale `qual:api` /
    // `qual:test_helper` markers are found during the TQ pass (that is where
    // the marked declarations and the production-call set already exist) and
    // join the `qual:allow` orphans below, so all three marker kinds surface
    // through one finding category.
    let stale_markers = std::mem::take(&mut secondary.stale_markers);
    let mut result = build_result(
        &mut all_results,
        summary,
        secondary,
        architecture_findings,
        config,
    );
    let orphans = collect_orphans(parsed, &suppression_lines, &result, config, stale_markers);
    result.summary.orphan_suppressions = orphans.len();
    result.findings.orphan_suppressions = orphans;
    result
}

/// Every marker to report: the `qual:allow` orphans, the stale bare markers
/// found in the TQ pass, and the `qual:allow(unsafe)` that stand twice; by
/// place.
/// Operation: three sources joined and sorted.
fn collect_orphans(
    parsed: &[(String, String, syn::File)],
    suppression_lines: &std::collections::HashMap<String, Vec<crate::findings::Suppression>>,
    result: &AnalysisResult,
    config: &Config,
    stale_markers: Vec<crate::domain::findings::OrphanSuppression>,
) -> Vec<crate::domain::findings::OrphanSuppression> {
    let invalid_qual_allow_lines = markers::collect_invalid_qual_allow_lines(parsed);
    let mut orphans = crate::app::orphan_suppressions::detect_orphan_suppressions(
        suppression_lines,
        &invalid_qual_allow_lines,
        result,
        config,
    );
    orphans.extend(stale_markers);
    let unsafe_allow_lines = markers::collect_unsafe_allow_lines(parsed);
    orphans.extend(crate::app::orphan_suppressions::duplicate_unsafe_markers(
        &unsafe_allow_lines,
    ));
    orphans.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
    orphans
}

/// Assemble the final AnalysisResult. The `_results` parameter is &mut to
/// allow callers to mutate before the move; the body moves it in.
/// Operation: struct construction, no own calls.
fn build_result(
    all_results: &mut Vec<FunctionAnalysis>,
    summary: Summary,
    secondary: SecondaryResults,
    architecture_findings: Vec<crate::domain::Finding>,
    config: &crate::config::Config,
) -> AnalysisResult {
    let names = super::projection::FunctionNames::new(all_results);
    let findings = crate::domain::AnalysisFindings {
        iosp: super::projection::project_iosp(all_results),
        complexity: super::projection::project_complexity(all_results, config),
        architecture: super::projection::project_architecture(&architecture_findings),
        dry: super::projection::project_dry(&secondary, &names),
        srp: super::projection::project_srp(
            secondary.srp.as_ref(),
            secondary.structural.as_ref(),
            &names,
        ),
        coupling: super::projection::project_coupling(
            secondary.coupling.as_ref(),
            secondary.structural.as_ref(),
        ),
        test_quality: super::projection::project_tq(secondary.tq.as_ref(), &names),
        orphan_suppressions: Vec::new(),
    };
    let data = super::projection::project_data(
        all_results,
        secondary.coupling.as_ref(),
        secondary.srp.as_ref(),
        config,
    );
    AnalysisResult {
        results: std::mem::take(all_results),
        summary,
        findings,
        data,
    }
}

/// The warnings about a coverage report: it cannot be read, or it measures
/// none of the analysed functions, and the analysed files written after it,
/// whose data is left out.
/// Operation: message formatting.
pub(crate) fn coverage_warnings(used: &crate::adapters::analyzers::tq::CoverageUse) -> Vec<String> {
    let path = &used.path;
    let left_out = match used.stale.is_empty() {
        true => "",
        false => " as they are now",
    };
    let reason = match &used.answer {
        Ok(true) => None,
        Ok(false) => Some(format!("measures none of the analysed functions{left_out}")),
        Err(why) => Some(format!("is no coverage report ({why})")),
    };
    let unused = reason.map(|reason| {
        format!(
            "Warning: the coverage report {path} {reason}; \
             TQ-003 falls back to the call graph, TQ-004 and TQ-005 do not run"
        )
    });
    let changed = (!used.stale.is_empty()).then(|| {
        format!(
            "Warning: {} changed after the coverage report {path} was written; \
             its data for them is left out: run the coverage again",
            used.stale.join(", ")
        )
    });
    unused.into_iter().chain(changed).collect()
}

/// Compute quality score and suppression ratio for the final summary, and
/// say what the coverage report measured.
/// Operation: arithmetic + threshold checks on summary fields.
fn finalize_summary(
    summary: &mut Summary,
    config: &Config,
    suppression_lines: &std::collections::HashMap<String, Vec<crate::findings::Suppression>>,
    parsed: &[(String, String, syn::File)],
    tq: Option<&crate::adapters::analyzers::tq::TqAnalysis>,
) {
    // What the TQ pass placed, not what a second read finds: a report that
    // parses may measure none of the analysed functions (other files,
    // another version of these), and claiming "measured" there is the belief
    // this field exists to prevent. Without the TQ pass nothing is measured.
    let used = tq.and_then(|tq| tq.coverage.as_ref());
    summary.coverage_measured = used.is_some_and(|used| used.answer == Ok(true));
    summary.measured_functions = used.map(|used| used.measured.clone()).unwrap_or_default();
    let warnings = used.map(coverage_warnings).unwrap_or_default();
    warnings.iter().for_each(|w| eprintln!("{w}"));
    summary.compute_quality_score(&config.weights.as_array());
    summary.all_suppressions = count_all_suppressions(suppression_lines, parsed);
    summary.suppression_ratio_exceeded = check_suppression_ratio(
        summary.total,
        summary.all_suppressions,
        config.max_suppression_ratio,
    );
}

/// Run a full analysis pipeline on a set of files and produce output.
/// Returns the `AnalysisResult` it printed, so callers (and tests) can observe
/// the orchestration's product rather than only its stdout side effect.
/// Integration: orchestrates read_and_parse_files, run_analysis, output_results.
pub(crate) fn analyze_and_output(
    path: &Path,
    config: &Config,
    output_format: &crate::cli::OutputFormat,
    verbose: bool,
    suggestions: bool,
) -> AnalysisResult {
    let files = collect_filtered_files(path, config);
    let parsed = read_and_parse_files(&files, path);
    let analysis = run_analysis(parsed, config);
    output_results(&analysis, output_format, verbose, suggestions, config);
    analysis
}

/// Output results in the requested format.
/// Integration: dispatches on the output format. Most branches use the
/// existing `print_*` wrappers (each a thin `<Reporter>.render() +
/// print` shim). Two branches construct reporters directly:
/// - AI variants pass the `AiOutputFormat` flag.
/// - Text constructs a `TextReporter` so it can post-print suggestions
///   when `--suggestions` is set (a Phase 9.5 cleanup folds that into
///   the reporter once `print_suggestions` migrates to a `format_*`
///   helper).
pub(crate) fn output_results(
    analysis: &AnalysisResult,
    output_format: &crate::cli::OutputFormat,
    verbose: bool,
    suggestions: bool,
    config: &crate::config::Config,
) {
    use crate::report;
    match output_format {
        crate::cli::OutputFormat::Json => report::print_json(analysis),
        crate::cli::OutputFormat::Github => report::print_github(analysis),
        crate::cli::OutputFormat::Dot => report::print_dot(&analysis.data),
        crate::cli::OutputFormat::Sarif => report::print_sarif(analysis),
        crate::cli::OutputFormat::Html => report::print_html(analysis),
        crate::cli::OutputFormat::Ai => report::print_ai(analysis, config),
        crate::cli::OutputFormat::AiJson => report::print_ai_json(analysis, config),
        crate::cli::OutputFormat::Text => print_text_report(analysis, verbose, suggestions),
    }
}

/// The text report, and the suggestions after it if they are asked for.
/// Operation: one condition, own calls in closures.
fn print_text_report(analysis: &AnalysisResult, verbose: bool, suggestions: bool) {
    let text = || {
        let entries = crate::report::findings_list::collect_all_findings(analysis);
        crate::report::text::print_text(analysis, &entries, verbose, None);
    };
    let suggest = || crate::report::print_suggestions(&analysis.results);
    text();
    if suggestions {
        suggest();
    }
}
