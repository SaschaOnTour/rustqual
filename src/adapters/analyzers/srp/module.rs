use std::collections::HashMap;

use syn::visit::Visit;

use crate::config::sections::SrpConfig;

pub(crate) use super::production_lines::count_production_lines;
use super::union_find::UnionFind;
use super::ModuleSrpWarning;

/// Information about a free (non-method) function collected from the AST.
pub(crate) struct FreeFunctionInfo {
    pub(crate) name: String,
    pub(crate) is_private: bool,
    pub(crate) statement_count: usize,
}

/// AST visitor that collects free function metadata for cohesion analysis.
struct FreeFunctionCollector<'a> {
    functions: &'a mut Vec<FreeFunctionInfo>,
}

impl<'ast, 'a> Visit<'ast> for FreeFunctionCollector<'a> {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.functions.push(FreeFunctionInfo {
            name: node.sig.ident.to_string(),
            is_private: matches!(node.vis, syn::Visibility::Inherited),
            statement_count: node.block.stmts.len(),
        });
        // Don't recurse into body — we only need function-level info
    }

    // Don't descend into impl blocks or nested modules
    fn visit_item_impl(&mut self, _node: &'ast syn::ItemImpl) {}
    fn visit_item_mod(&mut self, _node: &'ast syn::ItemMod) {}
    fn visit_item_trait(&mut self, _node: &'ast syn::ItemTrait) {}
}

/// Collect free functions from a parsed syntax tree.
/// Operation: creates visitor and walks items.
pub(crate) fn collect_free_functions(syntax: &syn::File) -> Vec<FreeFunctionInfo> {
    let mut functions = Vec::new();
    let mut collector = FreeFunctionCollector {
        functions: &mut functions,
    };
    collector.visit_file(syntax);
    functions
}

/// Count independent function clusters in a file using Union-Find.
/// Operation: Union-Find on private substantive functions using call graph.
pub(crate) fn count_independent_clusters(
    fn_info: &[FreeFunctionInfo],
    call_graph: &[(String, Vec<String>)],
    min_statements: usize,
) -> (usize, Vec<Vec<String>>) {
    let substantive: Vec<&FreeFunctionInfo> = fn_info
        .iter()
        .filter(|f| f.is_private && f.statement_count >= min_statements)
        .collect();
    if substantive.is_empty() {
        return (0, vec![]);
    }
    let name_to_idx: HashMap<&str, usize> = substantive
        .iter()
        .enumerate()
        .map(|(i, f)| (f.name.as_str(), i))
        .collect();
    let make_uf = |size| UnionFind::new(size);
    let mut uf = make_uf(substantive.len());
    let unite = |uf: &mut UnionFind, a: usize, b: usize| uf.union(a, b);
    let components = |uf: &mut UnionFind| uf.component_members();
    // Union-Find: unite private targets per caller + connect caller if private
    call_graph.iter().for_each(|(fn_name, targets)| {
        let private_targets: Vec<usize> = targets
            .iter()
            .filter_map(|t| name_to_idx.get(t.as_str()).copied())
            .collect();
        (1..private_targets.len()).for_each(|i| {
            unite(&mut uf, private_targets[0], private_targets[i]);
        });
        if let Some(&caller_idx) = name_to_idx.get(fn_name.as_str()) {
            if let Some(&first) = private_targets.first() {
                unite(&mut uf, caller_idx, first);
            }
        }
    });
    let component_members = components(&mut uf);
    let mut cluster_names: Vec<Vec<String>> = component_members
        .values()
        .map(|indices| {
            indices
                .iter()
                .map(|&i| substantive[i].name.clone())
                .collect()
        })
        .collect();
    cluster_names.iter_mut().for_each(|c| c.sort());
    cluster_names.sort();
    let count = cluster_names.len();
    (count, cluster_names)
}

/// Analyze module-level SRP: flag files whose production line count exceeds
/// the `file_length` threshold, or that have too many independent function
/// clusters.
///
/// Test files (per `cfg_test_files`) are length-checked against the
/// `[tests]`-resolved `file_length` instead of the production one; the
/// cohesion (independent-cluster) check is **production-only** because a test
/// file's independent `#[test]` fns are its purpose, not a low-cohesion smell.
/// Operation: iterates files, computes production lines, length score,
/// and (production-only) independent clusters via closures.
pub fn analyze_module_srp(
    parsed: &[(String, String, syn::File)],
    config: &SrpConfig,
    file_call_graph: &HashMap<String, Vec<(String, Vec<String>)>>,
    cfg_test_files: &std::collections::HashSet<String>,
    test_file_length: usize,
) -> Vec<ModuleSrpWarning> {
    parsed
        .iter()
        .filter_map(|(path, source, syntax)| {
            let is_test = cfg_test_files.contains(path);
            // `test_file_length` is resolved from `[tests]` (defaults to
            // production). Applied to test files only.
            let threshold = if is_test {
                test_file_length
            } else {
                config.file_length
            };
            let production_lines = count_production_lines(source);
            let score = compute_file_length_score(production_lines, threshold);

            // Cohesion is production-only: independent test fns are expected, so
            // a test file contributes no clusters (and the walk is skipped).
            let (cluster_count, cluster_names) = if is_test {
                (0, Vec::new())
            } else {
                let free_fns = collect_free_functions(syntax);
                let call_graph = file_call_graph
                    .get(path)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                count_independent_clusters(&free_fns, call_graph, config.min_cluster_statements)
            };

            // Strict `>`: a file exactly at the threshold still passes,
            // consistent with the other `max_*` thresholds in this crate.
            let has_length_warning = production_lines > threshold;
            // Use strict `>` for consistency with the other `max_*`
            // thresholds in this crate (max_cognitive, max_fan_in,
            // max_function_lines etc. all treat the configured value
            // as the highest allowed, warning only when exceeded).
            let has_cohesion_warning = cluster_count > config.max_independent_clusters;

            if has_length_warning || has_cohesion_warning {
                Some(ModuleSrpWarning {
                    module: path.clone(),
                    file: path.clone(),
                    production_lines,
                    length_limit: threshold,
                    length_score: score,
                    independent_clusters: cluster_count,
                    cluster_names,
                    suppressed: false,
                })
            } else {
                None
            }
        })
        .collect()
}

/// Severity ratio of a file's production length against the single
/// `file_length` threshold: `production_lines / threshold`. A value of
/// 1.0 means exactly at the limit; SRP_MODULE fires strictly above it
/// (see `analyze_module_srp`). Reported as metadata only — the SRP
/// dimension score is count-based, not score-weighted.
/// Operation: arithmetic with a zero-threshold guard.
pub(crate) fn compute_file_length_score(production_lines: usize, threshold: usize) -> f64 {
    // Misconfiguration guard: a zero threshold means every file is "over".
    if threshold == 0 {
        return 1.0;
    }
    production_lines as f64 / threshold as f64
}
