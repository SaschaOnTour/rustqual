//! Graphviz DOT call-graph visualisation.
//!
//! `DotReporter` renders the per-function call graph as a DOT diagram —
//! nodes coloured by IOSP classification, edges from each function's
//! own-calls. Data-only reporter: every finding view is `()` because
//! dot's user (someone piping into `dot -Tsvg`) doesn't want findings
//! cluttering the graph; only the IOSP function records become nodes
//! and edges.
//!
//! Pure-data Views: `build_iosp_data` projects FunctionRecords into
//! typed `DotNode`/`DotEdge` rows; `publish` renders them to DOT
//! syntax. Each node shows what its function measures against its limits,
//! and the nodes of a file stand in a cluster labelled with its length.

use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};

use crate::adapters::report::measured_rows::{against, measured_line};
use crate::domain::analysis_data::{
    FileRecord, FunctionClassification, FunctionRecord, ModuleCouplingRecord,
};
use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, CouplingFinding, DryFinding, IospFinding,
    OrphanSuppression, SrpFinding, TqFinding,
};
use crate::domain::{AnalysisData, AnalysisFindings};
use crate::ports::reporter::{ReporterImpl, Snapshot};
use crate::ports::Reporter;

pub struct DotReporter;

/// One graph-node, structured (no DOT syntax yet).
pub struct DotNode {
    /// The node's id, `n` and its place among the functions: names may
    /// repeat (`impl Display` and `impl Debug` both give `A::fmt`, even on
    /// one line) and read alike once made safe for an id (`A::f`, `A_f`).
    pub id: String,
    pub qualified_name: String,
    pub classification: FunctionClassification,
    pub file: String,
    /// `lines 7/47, cognitive 1/13, …`: the values against their limits.
    pub measured: String,
    /// `qual:allow(iosp)` excuses the violation, and nothing else.
    pub iosp_allowed: bool,
}

/// One graph-edge, between node ids.
pub struct DotEdge {
    pub from: String,
    pub to: String,
}

/// IOSP data view: nodes + edges, structured.
pub struct DotIospDataView {
    pub nodes: Vec<DotNode>,
    pub edges: Vec<DotEdge>,
}

impl ReporterImpl for DotReporter {
    type Output = String;

    type IospView = ();
    type ComplexityView = ();
    type DryView = ();
    type SrpView = ();
    type CouplingView = ();
    type TestQualityView = ();
    type ArchitectureView = ();
    type OrphanView = ();
    type IospDataView = DotIospDataView;
    type ComplexityDataView = ();
    type CouplingDataView = ();
    type FilesDataView = Vec<FileRecord>;

    fn build_iosp(&self, _: &[IospFinding]) {}
    fn build_complexity(&self, _: &[ComplexityFinding]) {}
    fn build_dry(&self, _: &[DryFinding]) {}
    fn build_srp(&self, _: &[SrpFinding]) {}
    fn build_coupling(&self, _: &[CouplingFinding]) {}
    fn build_test_quality(&self, _: &[TqFinding]) {}
    fn build_architecture(&self, _: &[ArchitectureFinding]) {}
    fn build_orphans(&self, _: &[OrphanSuppression]) {}

    /// IOSP data view: project function records into nodes + edges.
    fn build_iosp_data(&self, functions: &[FunctionRecord]) -> DotIospDataView {
        graph_of(functions)
    }

    fn build_complexity_data(&self, _fns: &[FunctionRecord]) {}
    fn build_files_data(&self, files: &[FileRecord]) -> Vec<FileRecord> {
        files.to_vec()
    }

    fn build_coupling_data(&self, _mods: &[ModuleCouplingRecord]) {}

    fn publish(&self, snapshot: Snapshot<Self>) -> String {
        let Snapshot {
            iosp: (),
            complexity: (),
            dry: (),
            srp: (),
            coupling: (),
            test_quality: (),
            architecture: (),
            orphans: (),
            iosp_data,
            complexity_data: (),
            coupling_data: (),
            files_data,
        } = snapshot;
        const HEADER: &str = "digraph rustqual {\n  rankdir=LR;\n  \
                              node [shape=box, style=filled, fontname=\"Helvetica\"];\n";
        const FOOTER: &str = "}\n";
        let mut out = String::new();
        out.push_str(HEADER);
        let labels: BTreeMap<&str, String> = files_data
            .iter()
            .map(|f| {
                let full = if f.nearly_full { ", nearly full" } else { "" };
                let length = against(f.production_lines, Some(f.length_limit));
                (f.file.as_str(), format!("{length}{full}"))
            })
            .collect();
        let mut by_file: BTreeMap<&str, Vec<&DotNode>> =
            labels.keys().map(|file| (*file, Vec::new())).collect();
        iosp_data
            .nodes
            .iter()
            .for_each(|n| by_file.entry(n.file.as_str()).or_default().push(n));
        by_file.iter().enumerate().for_each(|(i, (file, nodes))| {
            let length = labels.get(file).map_or(String::new(), |l| format!("  {l}"));
            let label = escape(&format!("{file}{length}"));
            out.push_str(&format!(
                "  subgraph \"cluster_{i}\" {{\n    label=\"{label}\";\n"
            ));
            nodes.iter().for_each(|n| out.push_str(&format_node(n)));
            // Graphviz draws no empty cluster, nor the length in its label.
            if nodes.is_empty() {
                out.push_str(&format!(
                    "    \"file_{i}\" [label=\"no functions\", shape=note, style=solid];\n"
                ));
            }
            out.push_str("  }\n");
        });
        iosp_data
            .edges
            .iter()
            .for_each(|e| out.push_str(&format_edge(e)));
        out.push_str(FOOTER);
        out
    }
}

/// Nodes and edges of `functions`. A call names its callee only, so it is
/// resolved by name, nearest first (see [`callees`]). A call to nothing the
/// graph knows draws no edge.
fn graph_of(functions: &[FunctionRecord]) -> DotIospDataView {
    let id = |i: usize| format!("n{i}");
    let nodes = functions
        .iter()
        .enumerate()
        .map(|(i, f)| DotNode {
            id: id(i),
            qualified_name: f.qualified_name.clone(),
            classification: f.classification,
            file: f.file.clone(),
            measured: measured_line(f),
            iosp_allowed: f.iosp_suppressed,
        })
        .collect();
    // Built once: each call looks at the functions of its name only.
    let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    functions
        .iter()
        .enumerate()
        .for_each(|(i, f)| by_name.entry(f.name.as_str()).or_default().push(i));
    // Two spellings of one call (`G::mk`, `Self::mk`) draw one edge.
    let mut drawn = HashSet::new();
    let edges = functions
        .iter()
        .enumerate()
        .flat_map(|(i, caller)| {
            let by_name = &by_name;
            caller.own_calls.iter().flat_map(move |callee| {
                let named = by_name
                    .get(last_segment(callee))
                    .map_or(&[][..], Vec::as_slice);
                callees(functions, named, caller, callee)
                    .into_iter()
                    .map(move |to| (i, to))
            })
        })
        .filter(|&pair| drawn.insert(pair))
        .map(|(from, to)| DotEdge {
            from: id(from),
            to: id(to),
        })
        .collect();
    DotIospDataView { nodes, edges }
}

/// The function name a recorded call ends in: `f` of `.f()`, `a::B::f`.
fn last_segment(callee: &str) -> &str {
    let callee = callee.trim_end_matches("()").trim_start_matches('.');
    callee.rsplit("::").next().unwrap_or(callee)
}

/// Which of `named` (the functions of the call's name) `callee` reaches,
/// nearest first: the caller's own impl (for a method call, `Self::f` or a
/// call through the caller's type), then its type in any impl (for a method
/// call), then the caller's file, then all. Within the first of these that
/// is not empty, those in the caller's file, if there are any: two types of
/// one name in two modules are not one type. A method call (`x.f()`)
/// reaches only what takes `self`. A call is recorded without generic
/// arguments (`G::mk` for `G<T>::mk`), and is compared that way.
/// Operation: candidate filtering.
fn callees(
    functions: &[FunctionRecord],
    named: &[usize],
    caller: &FunctionRecord,
    callee: &str,
) -> Vec<usize> {
    let callee = callee.trim_end_matches("()");
    let own_type = caller.parent_type.as_deref().map(type_name);
    let (callee, through_self) = match (callee.strip_prefix("Self::"), own_type) {
        (Some(rest), Some(own)) => (format!("{own}::{rest}"), true),
        _ => (callee.to_string(), false),
    };
    let method = callee.strip_prefix('.');
    let through_own_type = through_self
        || own_type.is_some_and(|own| {
            callee
                .strip_prefix(own)
                .is_some_and(|rest| rest.starts_with("::"))
        });
    let reached = |f: &FunctionRecord| match method {
        Some(name) => f.has_receiver && f.name == name,
        None => match f.parent_type.as_deref() {
            Some(parent) => {
                format!("{}::{}", type_name(parent), f.name) == callee || f.qualified_name == callee
            }
            None => f.qualified_name == callee,
        },
    };
    let all: Vec<usize> = named
        .iter()
        .copied()
        .filter(|&i| reached(&functions[i]))
        .collect();
    let nearest = |near: &dyn Fn(&FunctionRecord) -> bool| -> Vec<usize> {
        all.iter()
            .copied()
            .filter(|&i| near(&functions[i]))
            .collect()
    };
    fn type_of(f: &FunctionRecord) -> Option<&str> {
        f.parent_type.as_deref().map(type_name)
    }
    let own_impl =
        nearest(&|f| (method.is_some() || through_own_type) && f.parent_type == caller.parent_type);
    let same_type = nearest(&|f| method.is_some() && type_of(f) == type_of(caller));
    let same_file = nearest(&|f| f.file == caller.file);
    let found = [own_impl, same_type, same_file, all.clone()]
        .into_iter()
        .find(|found| !found.is_empty())
        .unwrap_or_default();
    let here: Vec<usize> = found
        .iter()
        .copied()
        .filter(|&i| functions[i].file == caller.file)
        .collect();
    if here.is_empty() {
        found
    } else {
        here
    }
}

/// The name of a type without its generic arguments, which only ever
/// follow it: `W<fn () -> u8>` → `W`. Reading the brackets instead would
/// trip over the `>` of `->` and of `{ N > 1 }`.
fn type_name(parent: &str) -> &str {
    parent.split('<').next().unwrap_or(parent).trim()
}

/// `text` as the inside of a quoted DOT string.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn classification_colours(c: FunctionClassification) -> (&'static str, &'static str) {
    match c {
        FunctionClassification::Integration => ("#c8e6c9", "#1b5e20"),
        FunctionClassification::Operation => ("#bbdefb", "#0d47a1"),
        FunctionClassification::Trivial => ("#f5f5f5", "#9e9e9e"),
        FunctionClassification::Violation => ("#ffcdd2", "#b71c1c"),
    }
}

fn node_id(id: &str) -> String {
    format!("\"{}\"", escape(id))
}

fn format_node(n: &DotNode) -> String {
    let id = node_id(&n.id);
    let (color, fontcolor) = classification_colours(n.classification);
    let allowed = if n.iosp_allowed {
        "\\n(iosp allowed)"
    } else {
        ""
    };
    format!(
        "    {id} [label=\"{}\\n{}{allowed}\", fillcolor=\"{color}\", fontcolor=\"{fontcolor}\"];\n",
        escape(&n.qualified_name),
        n.measured,
    )
}

fn format_edge(e: &DotEdge) -> String {
    let from = node_id(&e.from);
    let to = node_id(&e.to);
    format!("  {from} -> {to};\n")
}

/// Print analysis results as Graphviz DOT format for call-graph
/// visualisation. Thin wrapper around `DotReporter.render(...)`; uses
/// an empty `AnalysisFindings` because dot doesn't read findings.
pub fn print_dot(data: &AnalysisData) {
    let findings = AnalysisFindings::default();
    print!("{}", DotReporter.render(&findings, data));
}
