use std::collections::HashMap;

use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::config::Config;
use crate::findings::Suppression;
use crate::report::Summary;

/// Compute coupling analysis if enabled.
/// Operation: conditional check + module-qualified call.
pub(super) fn compute_coupling(
    parsed: &[(String, String, syn::File)],
    config: &Config,
) -> Option<crate::adapters::analyzers::coupling::CouplingAnalysis> {
    if !config.coupling.enabled {
        return None;
    }
    let mut coupling = crate::adapters::analyzers::coupling::analyze_coupling(parsed);
    if !config.coupling.check_sdp {
        coupling.sdp_violations.clear();
    }
    Some(coupling)
}

/// Count coupling warnings and update summary. Each module-level metric
/// (instability / fan-in / fan-out) is gated by a targeted
/// `allow(coupling, …)`; leaf modules (afferent=0) are instability-exempt.
/// Operation: iterates metrics, delegating the per-module decision.
pub(super) fn count_coupling_warnings(
    analysis: Option<&mut crate::adapters::analyzers::coupling::CouplingAnalysis>,
    config: &crate::config::sections::CouplingConfig,
    sups: &crate::app::coupling_suppressions::ModuleCouplingSuppressions,
    summary: &mut Summary,
) {
    let Some(analysis) = analysis else { return };
    for m in &mut analysis.metrics {
        m.warning = module_coupling_warns(m, config, sups);
        if m.warning {
            summary.coupling_warnings += 1;
        }
    }
    summary.coupling_cycles = analysis.cycles.len();
}

/// Whether a module has any unsuppressed coupling metric breach.
/// Operation: per-metric checks reaching the suppression helper.
fn module_coupling_warns(
    m: &crate::adapters::analyzers::coupling::CouplingMetrics,
    config: &crate::config::sections::CouplingConfig,
    sups: &crate::app::coupling_suppressions::ModuleCouplingSuppressions,
) -> bool {
    let inst = m.afferent > 0
        && m.instability > config.max_instability
        && !sups.suppresses(&m.module_name, "max_instability", Some(m.instability));
    let fan_in = m.afferent > config.max_fan_in
        && !sups.suppresses(&m.module_name, "max_fan_in", Some(m.afferent as f64));
    let fan_out = m.efferent > config.max_fan_out
        && !sups.suppresses(&m.module_name, "max_fan_out", Some(m.efferent as f64));
    inst || fan_in || fan_out
}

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
        files: Some(usage.cfg_test_files),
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
            crate::adapters::analyzers::dry::wildcards::detect_wildcard_imports(p)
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
                sup.spot.reaches(w.line, window)
                    && sup.suppresses(dry_dim, "wildcard_imports", None)
            });
        }
    });
}

/// Count SDP violations and update summary, excluding suppressed entries.
/// Operation: iteration + conditional counting, no own calls.
pub(super) fn count_sdp_violations(
    coupling: Option<&crate::adapters::analyzers::coupling::CouplingAnalysis>,
    config: &crate::config::sections::CouplingConfig,
    summary: &mut Summary,
) {
    let Some(coupling) = coupling else { return };
    if !config.check_sdp {
        return;
    }
    summary.sdp_violations = coupling
        .sdp_violations
        .iter()
        .filter(|v| !v.suppressed)
        .count();
}

/// Build per-file call graph from IOSP analysis results.
/// Operation: grouping + projection, no own calls.
pub(super) fn build_file_call_graph(
    results: &[FunctionAnalysis],
) -> HashMap<String, Vec<(String, Vec<String>)>> {
    let mut map: HashMap<String, Vec<(String, Vec<String>)>> = HashMap::new();
    for fa in results {
        map.entry(fa.file.clone())
            .or_default()
            .push((fa.name.clone(), fa.own_calls.clone()));
    }
    map
}

/// Compute SRP analysis if enabled.
/// Operation: conditional check + module-qualified call.
pub(super) fn compute_srp(
    parsed: &[(String, String, syn::File)],
    config: &Config,
    file_call_graph: &HashMap<String, Vec<(String, Vec<String>)>>,
) -> Option<crate::adapters::analyzers::srp::SrpAnalysis> {
    if !config.srp.enabled {
        return None;
    }
    let test_file_length = config.tests.file_length.unwrap_or(config.srp.file_length);
    Some(crate::adapters::analyzers::srp::analyze_srp(
        parsed,
        &config.srp,
        file_call_graph,
        test_file_length,
    ))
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
}

/// Populate SRP parameter count warnings from analysis results.
/// Operation: iteration + threshold comparison, no own calls.
pub(super) fn apply_parameter_warnings(
    results: &[crate::adapters::analyzers::iosp::FunctionAnalysis],
    srp: Option<&mut crate::adapters::analyzers::srp::SrpAnalysis>,
    config: &crate::config::sections::SrpConfig,
) {
    let Some(srp) = srp else { return };
    let max = config.max_parameters;
    // Emit a warning for every over-threshold function, open:
    // `mark_srp_suppressions` marks the excused ones afterwards, so the
    // orphan-suppression checker still sees what a `qual:allow(srp, …)`
    // marker covers. `qual:allow(iosp)` excuses none of them.
    srp.param_warnings = results
        .iter()
        .filter(|fa| !fa.is_trait_impl && fa.parameter_count > max)
        .map(|fa| crate::adapters::analyzers::srp::ParamSrpWarning {
            function_name: fa.qualified_name.clone(),
            file: fa.file.clone(),
            line: fa.line,
            parameter_count: fa.parameter_count,
            suppressed: false,
        })
        .collect();
}
