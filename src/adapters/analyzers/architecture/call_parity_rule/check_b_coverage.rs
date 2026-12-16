//! Per-adapter coverage aggregation + adapter-reachable-targets BFS
//! for Check B.
//!
//! `AdapterCoverage` aggregates each adapter's per-handler touchpoint
//! sets into one union per adapter — Check B's orphan probe needs the
//! per-adapter-level set, not the per-handler grain that
//! `HandlerTouchpoints` carries. The reachable-targets BFS expands
//! the union forward through target-internal callers so post-boundary
//! plumbing wired into adapter coverage stays silent (only genuine
//! orphans / dead islands surface).

use super::anchor_index::is_anchor_target_capability;
use super::pub_fns::PubFnInfo;
use super::workspace_graph::{canonical_name_for_pub_fn, CallGraph};
use super::HandlerTouchpoints;
use crate::adapters::analyzers::architecture::compiled::CompiledCallParity;
use std::collections::{HashMap, HashSet, VecDeque};

/// Per-adapter aggregated touchpoint set: union of every adapter
/// pub-fn's individual touchpoint set, keyed by adapter layer name.
pub(super) type AdapterCoverage = HashMap<String, HashSet<String>>;

/// Build the per-adapter coverage view by unioning the cached
/// touchpoint sets across each adapter's handlers. Deprecated
/// handlers are already filtered out of `touchpoints`.
/// Operation: nested fold over the cache.
pub(super) fn build_adapter_coverage(
    pub_fns_by_layer: &HashMap<String, Vec<PubFnInfo<'_>>>,
    touchpoints: &HandlerTouchpoints,
    cp: &CompiledCallParity,
) -> AdapterCoverage {
    let mut coverage: AdapterCoverage = HashMap::new();
    for adapter in &cp.adapters {
        let mut union: HashSet<String> = HashSet::new();
        if let Some(handlers) = pub_fns_by_layer.get(adapter) {
            for info in handlers {
                let canonical = canonical_name_for_pub_fn(info);
                if let Some(tps) = touchpoints.get(&canonical) {
                    union.extend(tps.iter().cloned());
                }
            }
        }
        coverage.insert(adapter.clone(), union);
    }
    coverage
}

/// Target-capability nodes transitively reachable from any adapter
/// touchpoint. Distinguishes post-boundary plumbing (silent) from
/// genuine orphans (flagged). Forward BFS over `graph.forward`,
/// gated by `is_target_capability_node` so trait anchors reached
/// via target-internal callers stay visible.
pub(super) fn build_adapter_reachable_targets(
    coverage: &AdapterCoverage,
    graph: &CallGraph,
    target_layer: &str,
    adapter_layers: &[String],
) -> HashSet<String> {
    let mut reachable: HashSet<String> = HashSet::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for tps in coverage.values() {
        for tp in tps {
            if reachable.insert(tp.clone()) {
                queue.push_back(tp.clone());
            }
        }
    }
    let probe = ReachProbe {
        graph,
        target_layer,
        adapter_layers,
    };
    while let Some(node) = queue.pop_front() {
        propagate_node(&probe, &node, &mut reachable, &mut queue);
    }
    reachable
}

/// Read-only inputs bundled to keep BFS-step helpers under the
/// SRP-parameter budget. Operation: data container.
struct ReachProbe<'a> {
    graph: &'a CallGraph,
    target_layer: &'a str,
    adapter_layers: &'a [String],
}

/// One BFS step: enqueue every target-capability successor of `node`
/// not already in the reachable set. Successors are the impl methods
/// behind a trait-method anchor, then the forward-edge callees.
///
/// Trait-method anchors are synthetic — no fn body to walk, but
/// `AnchorInfo` lists every impl method that satisfies the anchor.
/// A reaching adapter dispatches into those impls at runtime via the
/// trait, so they (and their own target-internal callees) must
/// propagate too. Without this, generic-fn dispatch chains like
/// `record_query::<Q> → Q::execute → impl_method → helper` would
/// surface `helper` as a false orphan even though the adapter reaches
/// it via the impl. Operation: per-successor enqueue.
fn propagate_node(
    probe: &ReachProbe<'_>,
    node: &str,
    reachable: &mut HashSet<String>,
    queue: &mut VecDeque<String>,
) {
    let anchor = probe.graph.trait_method_anchors.get(node).into_iter();
    let impls = anchor.flat_map(|info| info.impl_method_canonicals.iter());
    let callees = probe.graph.forward.get(node).into_iter().flatten();
    let is_capability = |canonical: &str| {
        is_target_capability_node(
            canonical,
            probe.graph,
            probe.target_layer,
            probe.adapter_layers,
        )
    };
    for next in impls.chain(callees) {
        if is_capability(next) && reachable.insert(next.clone()) {
            queue.push_back(next.clone());
        }
    }
}

/// True when `canonical` is a real target-layer graph node or a
/// trait-method anchor passing the unified target-capability rule.
/// Phantom edge sinks (e.g. fabricated `<Impl>::<method>` canonicals
/// from inherited-default impls) carry a cached `layer_of` but no
/// `forward` entry; they must not propagate as target capabilities.
pub(super) fn is_target_capability_node(
    canonical: &str,
    graph: &CallGraph,
    target_layer: &str,
    adapter_layers: &[String],
) -> bool {
    if graph.layer_of(canonical) == Some(target_layer) && graph.forward.contains_key(canonical) {
        return true;
    }
    graph
        .trait_method_anchors
        .get(canonical)
        .is_some_and(|info| is_anchor_target_capability(info, target_layer, adapter_layers))
}
