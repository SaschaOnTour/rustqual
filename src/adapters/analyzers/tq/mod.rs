pub(crate) mod assertions;
pub(crate) mod coverage;
pub(crate) mod coverage_paths;
pub(crate) mod dispatch;
pub(crate) mod executions;
pub(crate) mod lcov;
pub(crate) mod sut;
pub(crate) mod untested;

use crate::adapters::analyzers::dry::call_kinds::declaration_key;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use crate::adapters::analyzers::dry::body_uses::{CallGraph, TestUses, WRITTEN_ITEM};
use crate::adapters::analyzers::dry::dead_code::DeadCodeWarning;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

/// A single test quality warning.
#[derive(Debug, Clone)]
pub struct TqWarning {
    pub file: String,
    pub line: usize,
    /// 0-based column of the function's name: with file and line its identity.
    pub column: usize,
    pub function_name: String,
    pub kind: TqWarningKind,
    pub suppressed: bool,
}

/// The kind of test quality issue detected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TqWarningKind {
    /// TQ-001: Test function has no assertions.
    NoAssertion,
    /// TQ-002: Test function does not call any production function.
    NoSut,
    /// TQ-003: Production function is called from prod but never from any test.
    ///
    /// `measured` says how *this* finding was answered: true when the coverage
    /// report names the function (and recorded no execution), false when the
    /// report said nothing about it and the call graph decided alone. A global
    /// "a report was read" cannot stand in for it — a report covering some other
    /// function proves nothing about this one.
    Untested { measured: bool },
    /// TQ-004: Production function has 0 execution count in LCOV data.
    Uncovered,
    /// TQ-005: Logic occurrence at a line that is uncovered in LCOV data.
    UntestedLogic {
        uncovered_lines: Vec<(String, usize)>,
    },
}

/// Results of test quality analysis.
#[derive(Debug, Clone, Default)]
pub struct TqAnalysis {
    pub warnings: Vec<TqWarning>,
}

/// Input context for test quality analysis (bundles many params to stay under SRP threshold).
pub(crate) struct TqContext<'a> {
    pub parsed: &'a [(String, String, syn::File)],
    pub scope: &'a ProjectScope,
    pub config: &'a Config,
    pub declared_fns: &'a [DeclaredFunction],
    pub prod_calls: &'a HashSet<String>,
    pub test_calls: &'a HashSet<String>,
    pub test_uses: &'a [TestUses],
    /// What each body of code uses.
    pub call_graph: &'a CallGraph,
    pub all_results: &'a [FunctionAnalysis],
    pub dead_code: &'a [DeadCodeWarning],
    pub coverage_path: Option<&'a Path>,
}

/// Build the set of function names that transitively reach production code.
/// Operation: reverse BFS from production function names through the call graph.
pub(crate) fn build_reaches_prod_set(
    call_graph: &HashMap<String, Vec<String>>,
    declared_fns: &[DeclaredFunction],
) -> HashSet<String> {
    // Build reverse graph: callee → [callers]
    let mut reverse: HashMap<&str, Vec<&str>> = HashMap::new();
    for (caller, callees) in call_graph {
        for callee in callees {
            reverse
                .entry(callee.as_str())
                .or_default()
                .push(caller.as_str());
        }
    }
    // Seed: all production functions, by name and by what calls them.
    let keys = |f: &DeclaredFunction| [f.name.clone(), declaration_key(&f.name, f.is_method)];
    let mut reaches: HashSet<String> = declared_fns
        .iter()
        .filter(|f| !f.is_test)
        .flat_map(keys)
        .chain([WRITTEN_ITEM.to_string()])
        .collect();
    let mut queue: VecDeque<String> = reaches.iter().cloned().collect();
    // BFS backward: find all functions that transitively call prod functions
    while let Some(name) = queue.pop_front() {
        if let Some(callers) = reverse.get(name.as_str()) {
            callers.iter().for_each(|caller| {
                if reaches.insert(caller.to_string()) {
                    queue.push_back(caller.to_string());
                }
            });
        }
    }
    reaches
}

/// Analyze test quality across all parsed files.
/// Integration: orchestrates sub-detectors, no logic.
pub(crate) fn analyze_test_quality(ctx: &TqContext<'_>) -> TqAnalysis {
    let mut warnings = Vec::new();

    // Build complete call graph, then add real edges that model syn-visitor
    // dispatch (driver → the helper methods its visitor's overrides call), so
    // TQ-003 reachability flows through visitors the same way it does at runtime.
    let mut full_graph = ctx.call_graph.clone();
    for (from, tos) in dispatch::visitor_dispatch_edges(ctx.parsed) {
        full_graph.entry(from).or_default().extend(tos);
    }
    let reaches_prod = build_reaches_prod_set(&full_graph, ctx.declared_fns);

    let assertion_free = assertions::detect_assertion_free_tests(
        ctx.parsed,
        &ctx.config.test_quality.extra_assertion_macros,
    );
    warnings.extend(assertion_free);

    let no_sut =
        sut::detect_no_sut_tests(ctx.test_uses, ctx.scope, ctx.declared_fns, &reaches_prod);
    warnings.extend(no_sut);

    // Seed the tested set from test-reached calls only. Visitor `visit_*`
    // overrides and their helpers become reachable through the real dispatch
    // edges added above — no blanket "visitors are implicitly tested" seed.
    let analysed: HashSet<&str> = ctx
        .parsed
        .iter()
        .map(|(path, _, _)| path.as_str())
        .collect();
    let coverage = ctx
        .coverage_path
        .and_then(|p| coverage_paths::read_report(p, &ctx.config.root, &analysed));
    let mut seed: HashSet<String> = ctx.test_calls.iter().cloned().collect();
    seed.extend(executed_under_test(coverage.as_ref()));
    let transitive_tested = untested::build_transitive_tested_set(&seed, &full_graph);

    let untested_fns = untested::detect_untested_functions(
        ctx.declared_fns,
        ctx.prod_calls,
        &transitive_tested,
        ctx.dead_code,
        &named_in_report(coverage.as_ref()),
    );
    warnings.extend(untested_fns);

    coverage.iter().for_each(|lcov_data| {
        let uncovered = coverage::detect_uncovered_functions(ctx.all_results, lcov_data);
        let untested_logic = coverage::detect_untested_logic(ctx.all_results, lcov_data);
        warnings.extend(uncovered);
        warnings.extend(untested_logic);
    });

    TqAnalysis { warnings }
}

/// The functions a coverage report knows about at all, executed or not.
///
/// The complement of `executed_under_test`: a name in here that is *not* in
/// that set is a function the run measured and found unexecuted, which is a
/// measured answer to TQ-003. A name in neither is one the report never saw.
/// Operation: key collection over the aggregated report, own call in the closure.
fn named_in_report(
    coverage: Option<&std::collections::HashMap<String, lcov::LcovFileData>>,
) -> HashSet<String> {
    coverage
        .into_iter()
        .flat_map(|files| files.values())
        .flat_map(lcov::hits_by_function_name)
        .map(|(name, _)| name)
        .collect()
}

/// Whether a coverage report at `path` answered anything.
///
/// Not "can it be read": any text file parses into an empty result, so an
/// LLVM-IR dump or a stale artefact handed to `--coverage` reported
/// `"coverage": "measured"` while the analysis had fallen back to the call
/// graph entirely — the belief the flag exists to prevent.
///
/// Asked of `named_in_report`, the very set that decides each finding's
/// evidence, so the two cannot contradict each other: a finding is `Measured`
/// only when the report names its function, which makes this set non-empty.
/// Asking for a *positive* hit instead looked stricter and was wrong —
/// `FNDA:0,target` is an answer, not a silence, and the run-level flag then
/// said "call-graph-only" about a finding it had itself marked measured.
/// Trivial: delegates to the parser and the report's name set.
pub(crate) fn coverage_is_measured(
    path: &std::path::Path,
    root: &std::path::Path,
    analysed: &HashSet<&str>,
) -> bool {
    !named_in_report(coverage_paths::read_report(path, root, analysed).as_ref()).is_empty()
}

/// The functions the coverage run actually executed. When a report is present
/// this is measurement rather than inference: `FNDA` says a test ran the
/// function, whatever the call graph could or could not follow — a generic
/// helper reached only through a macro, a trait object, a build-time-generated
/// caller. It only ever adds to the tested set, so a missing or stale report
/// leaves the call-graph answer untouched.
///
/// Reads the same per-name aggregation TQ-004 uses, so the two cannot disagree
/// about which function a mangled symbol belongs to.
/// Operation: filter over the aggregated report, own call in the closure.
fn executed_under_test(
    coverage: Option<&std::collections::HashMap<String, lcov::LcovFileData>>,
) -> Vec<String> {
    coverage
        .into_iter()
        .flat_map(|files| files.values())
        .flat_map(lcov::hits_by_function_name)
        .filter(|(_, hits)| *hits > 0)
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests;
