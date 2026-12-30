pub(crate) mod assertions;
pub(crate) mod coverage;
pub(crate) mod coverage_paths;
pub(crate) mod dispatch;
pub(crate) mod executions;
pub(crate) mod llvm_json;
mod named_items;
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
    /// TQ-004: Production function has 0 execution count in the coverage report.
    Uncovered,
    /// TQ-005: Logic that never ran, by the count at the place it is
    /// evaluated (its line's where the report counts no region there).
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
    let keys = |f: &DeclaredFunction| {
        let keyed = declaration_key(&f.name, f.call_form);
        std::iter::once(f.name.clone()).chain(keyed)
    };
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
    let analysed: HashMap<&str, &str> = ctx
        .parsed
        .iter()
        .map(|(path, source, _)| (path.as_str(), source.as_str()))
        .collect();
    let coverage = ctx
        .coverage_path
        .and_then(|p| coverage_paths::read_report(p, &ctx.config.root, &analysed).ok());
    let runs = runs_of(ctx.all_results, coverage.as_ref());
    let seed: HashSet<String> = ctx.test_calls.iter().cloned().collect();
    let mut transitive_tested = untested::build_transitive_tested_set(&seed, &full_graph);
    let ran = executed_under_test(ctx.declared_fns, &runs);
    transitive_tested.extend(untested::reached_beyond(&ran, &full_graph));

    let untested_fns = untested::detect_untested_functions(
        ctx.declared_fns,
        ctx.prod_calls,
        &transitive_tested,
        ctx.dead_code,
        &runs,
    );
    warnings.extend(untested_fns);

    coverage.iter().for_each(|report| {
        let uncovered = coverage::detect_uncovered_functions(ctx.all_results, &runs);
        let untested_logic = coverage::detect_untested_logic(ctx.all_results, report, &runs);
        warnings.extend(uncovered);
        warnings.extend(untested_logic);
    });

    TqAnalysis { warnings }
}

/// How often each analysed function ran, by place; empty without a report.
/// Operation: option handling, own call in the closure.
fn runs_of(
    all_results: &[FunctionAnalysis],
    coverage: Option<&HashMap<String, llvm_json::FileCoverage>>,
) -> HashMap<executions::Place, u64> {
    let by_place = |report| executions::runs_by_place(all_results, report);
    coverage.map(by_place).unwrap_or_default()
}

/// Whether a coverage report at `path` answered anything.
///
/// Not "can it be read": an export that parses may still name none of the
/// analysed files (a stale artefact, another project's), and claiming
/// `"coverage": "measured"` while the analysis has fallen back to the call
/// graph entirely is the belief the flag exists to prevent.
///
/// A finding is `Measured` only when the report has a run of its function,
/// which needs a function record in its file; so asking whether the report
/// records any function of an analysed file cannot contradict it. Asking
/// for a *positive* hit instead looked stricter and was wrong —
/// a run of 0 is an answer, not a silence, and the run-level flag then
/// said "call-graph-only" about a finding it had itself marked measured.
/// Why not, where the report cannot be read.
/// Operation: parse, then one emptiness check.
pub(crate) fn coverage_is_measured(
    path: &std::path::Path,
    root: &std::path::Path,
    analysed: &HashMap<&str, &str>,
) -> Result<bool, String> {
    coverage_paths::read_report(path, root, analysed)
        .map(|files| files.values().any(|data| !data.functions.is_empty()))
}

/// The functions the coverage run actually executed, as the keys their
/// bodies are reached by: a free function's or a method's own key, an
/// associated function's name. When a report is present this is
/// measurement rather than inference — whatever the call graph could or
/// could not follow, a generic helper reached only through a macro, a trait
/// object, a build-time-generated caller. Keyed by the function that ran,
/// not its name: a run of the free `q` says nothing about the method `q`.
/// Operation: filter over the declared functions, own call in the closure.
fn executed_under_test(
    declared_fns: &[DeclaredFunction],
    runs: &HashMap<executions::Place, u64>,
) -> HashSet<String> {
    let key = |f: &DeclaredFunction| declaration_key(&f.name, f.call_form);
    declared_fns
        .iter()
        .filter(|f| {
            runs.get(&(f.file.clone(), f.line, f.column))
                .is_some_and(|h| *h > 0)
        })
        .map(|f| key(f).unwrap_or_else(|| f.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests;
