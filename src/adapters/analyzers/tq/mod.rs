pub(crate) mod assertions;
pub(crate) mod coverage;
pub(crate) mod dispatch;
pub(crate) mod lcov;
pub(crate) mod sut;
pub(crate) mod untested;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use syn::visit::Visit;

use crate::adapters::analyzers::dry::components::{component_names, rendered_tags};
use crate::adapters::analyzers::dry::dead_code::DeadCodeWarning;
use crate::adapters::analyzers::dry::test_uses::TestUses;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::macro_tokens;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::adapters::shared::use_tree::leaves;
use crate::config::Config;

/// A single test quality warning.
#[derive(Debug, Clone)]
pub struct TqWarning {
    pub file: String,
    pub line: usize,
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
    pub all_results: &'a [FunctionAnalysis],
    pub dead_code: &'a [DeadCodeWarning],
    pub coverage_path: Option<&'a Path>,
}

/// Collects per-function call targets from ALL function bodies (including ignored functions).
/// Used to build a complete call graph for TQ transitive analysis.
#[derive(Default)]
struct FullCallGraphCollector {
    functions: Vec<(String, Vec<String>)>,
    current_fn: Option<String>,
    current_calls: Vec<String>,
    /// Inside `stringify!`.
    spelled: bool,
}

/// The graph's name for a component's type. Apart from the functions: a type
/// path leads to no plain function it shares a name with.
/// Operation: formatting, no own calls.
fn component_type(name: &str) -> String {
    format!("type {name}")
}

/// The types a path is given: `Comp` of `Renderer::<Comp>::new`.
/// Operation: argument selection, no own calls.
fn type_arguments(path: &syn::Path) -> impl Iterator<Item = String> + '_ {
    let arguments = path.segments.iter().filter_map(|s| match &s.arguments {
        syn::PathArguments::AngleBracketed(given) => Some(&given.args),
        _ => None,
    });
    arguments.flatten().filter_map(|argument| match argument {
        syn::GenericArgument::Type(syn::Type::Path(named)) => {
            let last = named.path.segments.last();
            last.map(|last| last.ident.to_string())
        }
        _ => None,
    })
}

impl<'ast> Visit<'ast> for FullCallGraphCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let prev_fn = self.current_fn.take();
        let prev_calls = std::mem::take(&mut self.current_calls);
        let name = node.sig.ident.to_string();
        self.current_fn = Some(name.clone());
        syn::visit::visit_item_fn(self, node);
        // The names a component goes by lead to it, as a type and, in leptos,
        // as the function `MyCard()`.
        let names = component_names(node).into_iter();
        let nodes = names.flat_map(|(alias, _)| [component_type(&alias), alias]);
        self.functions
            .extend(nodes.map(|node| (node, vec![name.clone()])));
        self.functions
            .push((name, std::mem::take(&mut self.current_calls)));
        self.current_fn = prev_fn;
        self.current_calls = prev_calls;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let prev_fn = self.current_fn.take();
        let prev_calls = std::mem::take(&mut self.current_calls);
        let name = node.sig.ident.to_string();
        self.current_fn = Some(name.clone());
        syn::visit::visit_impl_item_fn(self, node);
        self.functions
            .push((name, std::mem::take(&mut self.current_calls)));
        self.current_fn = prev_fn;
        self.current_calls = prev_calls;
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if self.current_fn.is_some() {
            if let syn::Expr::Path(ref p) = *node.func {
                if let Some(last) = p.path.segments.last() {
                    self.current_calls.push(last.ident.to_string());
                }
            }
        }
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if self.current_fn.is_some() {
            self.current_calls.push(node.method.to_string());
        }
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        // Catch function references passed as arguments (e.g. `.for_each(print_srp_section)`)
        if self.current_fn.is_some() {
            if let Some(last) = node.path.segments.last() {
                self.current_calls.push(last.ident.to_string());
            }
        }
        // A component handed to what renders it: `Renderer::<Comp>::new()`.
        if self.current_fn.is_some() && !self.spelled {
            let given = type_arguments(&node.path).map(|name| component_type(&name));
            self.current_calls.extend(given);
        }
        syn::visit::visit_expr_path(self, node);
    }

    /// A renamed component is rendered by its new name.
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        let renames = leaves(&node.tree).renames.into_iter();
        let types = |(alias, original): (String, String)| {
            (component_type(&alias), vec![component_type(&original)])
        };
        self.functions.extend(renames.map(types));
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let outer = self.spelled;
        self.spelled |= macro_tokens::only_spells(node);
        // Macro bodies are opaque to syn's visitor; recover embedded exprs so
        // calls inside vec![], assert!(), format!() — including the `;`-repeat
        // and block-bodied forms — become edges in the graph. Without this,
        // TQ-003 misses reachability through macro-wrapped calls
        // (e.g. `vec![make_unmatched(path)]`).
        macro_tokens::recover_exprs(&node.tokens)
            .iter()
            .for_each(|expr| syn::visit::visit_expr(self, expr));
        // Always also harvest call/construction-position idents so reachability
        // flows through component renders. DSL components use struct syntax
        // (`Component { .. }`) the structured visit parses but does not record as
        // a call. Harvesting only call/construction position (not prop keys)
        // keeps it tight; for TQ-003 it can only suppress a false "untested",
        // never raise one.
        if self.current_fn.is_some() {
            self.current_calls
                .extend(macro_tokens::idents_in_call_position(&node.tokens));
        }
        // So does a tag, which renders through the type a component macro made
        // of the function. Other names in a foreign syntax are no edges yet.
        if self.current_fn.is_some() && !self.spelled {
            let tags = rendered_tags(node).into_iter();
            self.current_calls
                .extend(tags.flat_map(|tag| [component_type(&tag), tag]));
        }
        syn::visit::visit_macro(self, node);
        self.spelled = outer;
    }
}

/// Build a per-function call graph from all parsed files, including ignored functions.
/// Operation: AST walking, no own calls.
pub(crate) fn build_full_call_graph(
    parsed: &[(String, String, syn::File)],
) -> HashMap<String, Vec<String>> {
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for (_, _, syntax) in parsed {
        let mut collector = FullCallGraphCollector::default();
        collector.visit_file(syntax);
        for (name, calls) in collector.functions {
            graph.entry(name).or_default().extend(calls);
        }
    }
    graph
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
    // Seed: all production function names
    let mut reaches: HashSet<String> = declared_fns
        .iter()
        .filter(|f| !f.is_test)
        .map(|f| f.name.clone())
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
    let mut full_graph = build_full_call_graph(ctx.parsed);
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
    let coverage = ctx.coverage_path.and_then(|p| lcov::parse_lcov(p).ok());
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
pub(crate) fn coverage_is_measured(path: &std::path::Path) -> bool {
    !named_in_report(lcov::parse_lcov(path).ok().as_ref()).is_empty()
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
