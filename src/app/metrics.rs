use std::collections::HashMap;

use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::config::Config;
use crate::domain::analysis_data::FunctionLimits;
use crate::findings::Suppression;
use crate::report::Summary;

/// Run a detection pass if enabled, returning empty vec when disabled.
/// Operation: conditional guard + closure invocation (lenient).
pub(super) fn run_guarded_detection<T>(
    enabled: bool,
    detect: impl FnOnce(&[(String, String, syn::File)], &Config) -> Vec<T>,
    parsed: &[(String, String, syn::File)],
    config: &Config,
) -> Vec<T> {
    if !enabled {
        return vec![];
    }
    detect(parsed, config)
}

/// Results from all DRY detection passes.
pub(super) struct DryResults {
    pub(super) duplicates: Vec<crate::adapters::analyzers::dry::functions::DuplicateGroup>,
    pub(super) dead_code: Vec<crate::adapters::analyzers::dry::dead_code::DeadCodeWarning>,
    pub(super) dead_types: Vec<crate::adapters::analyzers::dry::dead_types::DeadTypeWarning>,
    pub(super) unread_fields:
        Vec<crate::adapters::analyzers::dry::unread_fields::UnreadFieldWarning>,
    pub(super) fragments: Vec<crate::adapters::analyzers::dry::fragments::FragmentGroup>,
    pub(super) boilerplate: Vec<crate::adapters::analyzers::dry::boilerplate::BoilerplateFind>,
    pub(super) wildcard_warnings:
        Vec<crate::adapters::analyzers::dry::wildcards::WildcardImportWarning>,
}

/// DRY-002: functions nothing calls.
/// Operation: guarded detection, own calls hidden in the closure.
fn run_dead_code_detection(
    usage: &Usage<'_>,
    config: &Config,
) -> Vec<crate::adapters::analyzers::dry::dead_code::DeadCodeWarning> {
    run_guarded_detection(
        config.duplicates.enabled && config.duplicates.detect_dead_code,
        |_, _| crate::adapters::analyzers::dry::dead_code::detect_dead_code(usage),
        usage.parsed,
        config,
    )
}

/// DRY-006: types and constants nothing refers to.
/// Operation: guarded detection, own calls hidden in the closure.
fn run_dead_type_detection(
    usage: &Usage<'_>,
    config: &Config,
) -> Vec<crate::adapters::analyzers::dry::dead_types::DeadTypeWarning> {
    run_guarded_detection(
        config.duplicates.enabled && config.duplicates.detect_dead_types,
        |_, _| crate::adapters::analyzers::dry::dead_types::detect_dead_types(usage),
        usage.parsed,
        config,
    )
}

/// DRY-007: fields production does not read, but for those of `dead_types`.
/// Operation: guarded detection, own calls hidden in the closure.
fn run_unread_field_detection(
    usage: &Usage<'_>,
    config: &Config,
    dead_types: &[crate::adapters::analyzers::dry::dead_types::DeadTypeWarning],
) -> Vec<crate::adapters::analyzers::dry::unread_fields::UnreadFieldWarning> {
    run_guarded_detection(
        config.duplicates.enabled && config.duplicates.detect_unread_fields,
        |_, _| {
            crate::adapters::analyzers::dry::unread_fields::detect_unread_fields(usage, dead_types)
        },
        usage.parsed,
        config,
    )
}

/// DRY-003: duplicate fragments.
/// Operation: guarded detection, own calls hidden in the closure.
fn run_fragment_detection(
    parsed: &[(String, String, syn::File)],
    config: &Config,
    test_code: &crate::adapters::analyzers::dry::token_threshold::TestCode<'_>,
) -> Vec<crate::adapters::analyzers::dry::fragments::FragmentGroup> {
    run_guarded_detection(
        config.duplicates.enabled,
        |p, c| {
            crate::adapters::analyzers::dry::fragments::detect_fragments(
                p,
                &c.duplicates,
                test_code,
            )
        },
        parsed,
        config,
    )
}

/// Run all DRY detection passes (duplicates, dead code, dead types, unread
/// fields, fragments, boilerplate, wildcards).
/// Integration: orchestrates detection sub-functions, no logic.
pub(super) fn run_dry_detection(
    usage: &Usage<'_>,
    config: &Config,
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) -> DryResults {
    let parsed = usage.parsed;
    let test_code = crate::adapters::analyzers::dry::token_threshold::TestCode {
        min_tokens: config.tests.min_tokens,
        files: Some(&usage.workspace.cfg_test_files),
    };
    let duplicates = run_guarded_detection(
        config.duplicates.enabled,
        |p, c| {
            crate::adapters::analyzers::dry::functions::detect_duplicates(
                p,
                &c.duplicates,
                &test_code,
            )
        },
        parsed,
        config,
    );
    let dead_code = run_dead_code_detection(usage, config);
    let dead_types = run_dead_type_detection(usage, config);
    let unread_fields = run_unread_field_detection(usage, config, &dead_types);
    let fragments = run_fragment_detection(parsed, config, &test_code);
    let boilerplate = run_guarded_detection(
        config.boilerplate.enabled,
        |p, c| crate::adapters::analyzers::dry::boilerplate::detect_boilerplate(p, &c.boilerplate),
        parsed,
        config,
    );
    let mut wildcard_warnings = run_guarded_detection(
        config.duplicates.detect_wildcard_imports,
        |p, c| {
            if !c.duplicates.enabled {
                return vec![];
            }
            crate::adapters::analyzers::dry::wildcards::detect_wildcard_imports(
                p,
                &usage.workspace.cfg_test_files,
            )
        },
        parsed,
        config,
    );
    mark_wildcard_suppressions(&mut wildcard_warnings, suppression_lines);

    DryResults {
        duplicates,
        dead_code,
        dead_types,
        unread_fields,
        fragments,
        boilerplate,
        wildcard_warnings,
    }
}

/// Count unsuppressed DRY finding entries and update summary.
/// Operation: iteration + filtering + summation on DRY result vectors (no own calls).
pub(super) fn count_dry_findings(
    dry: &DryResults,
    repeated_matches: &[crate::adapters::analyzers::dry::match_patterns::RepeatedMatchGroup],
    summary: &mut Summary,
) {
    summary.dead_code_warnings = dry.dead_code.len();
    summary.dead_type_warnings = dry.dead_types.len();
    summary.unread_field_warnings = dry.unread_fields.len();
    summary.wildcard_import_warnings = dry
        .wildcard_warnings
        .iter()
        .filter(|w| !w.suppressed)
        .count();
    summary.duplicate_groups = dry
        .duplicates
        .iter()
        .filter(|g| !g.suppressed)
        .map(|g| g.entries.len())
        .sum();
    summary.fragment_groups = dry
        .fragments
        .iter()
        .filter(|g| !g.suppressed)
        .map(|g| g.entries.len())
        .sum();
    summary.boilerplate_warnings = dry.boilerplate.iter().filter(|b| !b.suppressed).count();
    summary.repeated_match_groups = repeated_matches
        .iter()
        .filter(|g| !g.suppressed)
        .map(|g| g.entries.len())
        .sum();
}

/// Mark wildcard import warnings as suppressed based on `// qual:allow(dry)` comments.
/// Operation: iteration + suppression check, no own calls.
pub(super) fn mark_wildcard_suppressions(
    warnings: &mut [crate::adapters::analyzers::dry::wildcards::WildcardImportWarning],
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    let dry_dim = crate::findings::Dimension::Dry;
    // Window width shared with the orphan detector, see
    // `app::suppression_windows::WILDCARD`.
    let window = super::suppression_windows::WILDCARD;
    warnings.iter_mut().for_each(|w| {
        if let Some(sups) = suppression_lines.get(&w.file) {
            w.suppressed = sups.iter().any(|sup| {
                sup.spot.reaches(w.line, Some(w.column), window)
                    && sup.suppresses(dry_dim, "wildcard_imports", None)
            });
        }
    });
}

/// Build per-file call graph from IOSP analysis results.
/// Operation: grouping + projection, no own calls.
pub(super) fn build_file_call_graph(
    results: &[FunctionAnalysis],
) -> HashMap<String, Vec<(String, Vec<String>)>> {
    let mut map: HashMap<String, Vec<(String, Vec<String>)>> = HashMap::new();
    // A function inside another one is reached through it alone, so what
    // it calls ties the outer function to that: one row for both, found by
    // where the outer function's name stands (namesakes in a file, `new` of
    // two types, keep a row each), since the cohesion check leaves a public
    // outer function out and ties only what one row calls.
    let mut rows_at: HashMap<(&str, usize, usize), usize> = HashMap::new();
    for fa in results {
        let outer = fa.enclosing.as_ref().and_then(|e| e.function.as_ref());
        let (owner, line, column) = match outer {
            Some(o) => (&o.name, o.line, o.column),
            None => (&fa.name, fa.line, fa.column),
        };
        let rows = map.entry(fa.file.clone()).or_default();
        let next = rows.len();
        let row = *rows_at.entry((&fa.file, line, column)).or_insert(next);
        match rows.get_mut(row) {
            Some((_, calls)) => calls.extend(fa.own_calls.iter().cloned()),
            None => rows.push((owner.clone(), fa.own_calls.clone())),
        }
    }
    map
}

/// Compute SRP analysis if enabled.
/// Integration: the analysis, if the config asks for it.
pub(super) fn compute_srp(
    parsed: &[(String, String, syn::File)],
    config: &Config,
    file_call_graph: &HashMap<String, Vec<(String, Vec<String>)>>,
    workspace: &crate::adapters::shared::workspace::Workspace,
) -> Option<crate::adapters::analyzers::srp::SrpAnalysis> {
    let test_file_length = config.tests.file_length.unwrap_or(config.srp.file_length);
    let analyze = || {
        crate::adapters::analyzers::srp::analyze_srp(
            parsed,
            &config.srp,
            file_call_graph,
            test_file_length,
            workspace,
        )
    };
    config.srp.enabled.then(analyze)
}

/// Count SRP warnings and update summary, excluding suppressed entries.
/// Operation: iteration + conditional counting, no own calls.
pub(super) fn count_srp_warnings(
    srp: Option<&crate::adapters::analyzers::srp::SrpAnalysis>,
    summary: &mut Summary,
) {
    let Some(srp) = srp else { return };
    summary.srp_struct_warnings = srp.struct_warnings.iter().filter(|w| !w.suppressed).count();
    summary.srp_module_warnings = srp.module_warnings.iter().filter(|w| !w.suppressed).count();
    summary.srp_param_warnings = srp.param_warnings.iter().filter(|w| !w.suppressed).count();
    summary.srp_name_warnings = srp.name_warnings.iter().filter(|w| !w.suppressed).count();
}

/// Populate SRP parameter count warnings from analysis results.
/// Operation: iteration + threshold comparison, no own calls.
pub(super) fn apply_parameter_warnings(
    results: &[crate::adapters::analyzers::iosp::FunctionAnalysis],
    srp: Option<&mut crate::adapters::analyzers::srp::SrpAnalysis>,
    config: &crate::config::Config,
) {
    let Some(srp) = srp else { return };
    let limit = |fa| crate::app::limits::function_limits(fa, config).parameters;
    // Emit a warning for every over-threshold function, open:
    // `mark_srp_suppressions` marks the excused ones afterwards, so the
    // orphan-suppression checker still sees what a `qual:allow(srp, …)`
    // marker covers. `qual:allow(iosp)` excuses none of them.
    srp.param_warnings = results
        .iter()
        .filter(|fa| FunctionLimits::over(limit(fa), fa.parameter_count))
        .map(|fa| crate::adapters::analyzers::srp::ParamSrpWarning {
            function_name: fa.qualified_name.clone(),
            file: fa.file.clone(),
            line: fa.line,
            column: fa.column,
            parameter_count: fa.parameter_count,
            suppressed: false,
        })
        .collect();
}
