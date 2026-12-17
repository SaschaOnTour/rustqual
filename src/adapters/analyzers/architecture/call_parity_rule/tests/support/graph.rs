//! Call-graph construction and edge-inspection helpers.

use super::{borrowed_files, empty_cfg_test, ports_app_cli_mcp, three_layer, Workspace};
use crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::build_call_graph;
use crate::adapters::analyzers::architecture::layer_rule::LayerDefinitions;
use std::collections::HashSet;

/// Build only the workspace call graph and return it for direct
/// inspection (node membership, edge presence). Integration: thin
/// wrapper over `build_call_graph` that consumes the same workspace
/// shape as the higher-level helpers.
pub(crate) fn build_graph_only(
    ws: &Workspace,
    layers: &LayerDefinitions,
    cfg_test: &HashSet<String>,
    transparent_wrappers: &HashSet<String>,
) -> crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::CallGraph {
    let borrowed = borrowed_files(ws);
    let crate_root_modules =
        crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::collect_crate_root_modules(&borrowed);
    let workspace_module_paths =
        crate::adapters::analyzers::architecture::call_parity_rule::local_symbols::collect_workspace_module_paths(&borrowed);
    let workspace = crate::adapters::analyzers::architecture::call_parity_rule::local_symbols::WorkspaceLookup {
        cfg_test_files: cfg_test,
        crate_root_modules: &crate_root_modules,
        workspace_module_paths: &workspace_module_paths,
    };
    build_call_graph(
        &borrowed,
        &ws.aliases_per_file,
        layers,
        transparent_wrappers,
        &workspace,
    )
}

/// Build a call graph for the common test case: the `ports_app_cli_mcp`
/// layer layout, no cfg-test files, no transparent wrappers. Tests that
/// need a different layout / cfg-test set / wrappers call `build_graph_only`
/// directly.
pub(crate) fn graph_of(
    ws: &Workspace,
) -> crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::CallGraph {
    build_graph_only(ws, &ports_app_cli_mcp(), &empty_cfg_test(), &HashSet::new())
}

/// Like [`graph_of`] but with the simpler `three_layer` layout.
pub(crate) fn graph_3l(
    ws: &Workspace,
) -> crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::CallGraph {
    build_graph_only(ws, &three_layer(), &empty_cfg_test(), &HashSet::new())
}

/// Does `graph` contain a forward edge `from → to`? Used by workspace-
/// level edge-tracing assertions across the call_parity test suite.
/// Operation: HashMap + HashSet lookup.
pub(crate) fn graph_contains_edge(
    graph: &crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::CallGraph,
    from: &str,
    to: &str,
) -> bool {
    graph
        .forward
        .get(from)
        .is_some_and(|callees| callees.contains(to))
}

/// Sorted list of callees from `from` for assertion-message context.
/// Returns `Vec<&str>` borrowing from the graph for a stable, readable
/// debug output. Operation: HashMap lookup + sort.
pub(crate) fn callees_of<'g>(
    graph: &'g crate::adapters::analyzers::architecture::call_parity_rule::workspace_graph::CallGraph,
    from: &str,
) -> Vec<&'g str> {
    graph
        .forward
        .get(from)
        .map(|set| {
            let mut v: Vec<&str> = set.iter().map(String::as_str).collect();
            v.sort();
            v
        })
        .unwrap_or_default()
}
