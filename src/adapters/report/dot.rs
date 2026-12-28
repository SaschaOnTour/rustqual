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
    /// The node's id: the qualified name if no other function has it, else
    /// with its file, else with its file and line.
    pub id: String,
    pub qualified_name: String,
    pub classification: FunctionClassification,
    pub file: String,
    /// `lines 7/47, cognitive 1/13, …`: the values against their limits.
    pub measured: String,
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
        let visible: Vec<&FunctionRecord> =
            functions.iter().filter(|f| !f.iosp_suppressed).collect();
        graph_of(&visible)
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

/// Nodes and edges of `functions`. A call names its callee only, so where
/// several functions have that name it reaches those in the caller's file,
/// or every one of them if the caller's file has none.
fn graph_of(functions: &[&FunctionRecord]) -> DotIospDataView {
    let mut by_name: BTreeMap<&str, Vec<&FunctionRecord>> = BTreeMap::new();
    functions
        .iter()
        .for_each(|f| by_name.entry(&f.qualified_name).or_default().push(f));
    // Unique as it is, else with its file, else with its line too
    // (`impl Display` and `impl Debug` both give `A::fmt`).
    let id = |f: &FunctionRecord| {
        let named = &by_name[f.qualified_name.as_str()];
        match named.iter().filter(|g| g.file == f.file).count() {
            _ if named.len() == 1 => f.qualified_name.clone(),
            1 => format!("{}::{}", f.file, f.qualified_name),
            _ => format!("{}:{}::{}", f.file, f.line, f.qualified_name),
        }
    };
    let nodes = functions
        .iter()
        .map(|f| DotNode {
            id: id(f),
            qualified_name: f.qualified_name.clone(),
            classification: f.classification,
            file: f.file.clone(),
            measured: measured_line(f),
        })
        .collect();
    let callees = |caller: &FunctionRecord, callee: &str| -> Vec<String> {
        let Some(named) = by_name.get(callee) else {
            return vec![callee.to_string()];
        };
        let local: Vec<&&FunctionRecord> = named.iter().filter(|f| f.file == caller.file).collect();
        match local.as_slice() {
            [] => named.iter().map(|f| id(f)).collect(),
            local => local.iter().map(|f| id(f)).collect(),
        }
    };
    let edges = functions
        .iter()
        .flat_map(|f| {
            let from = id(f);
            f.own_calls
                .iter()
                .flat_map(move |callee| callees(f, callee))
                .map(move |to| DotEdge {
                    from: from.clone(),
                    to,
                })
        })
        .collect();
    DotIospDataView { nodes, edges }
}

/// `text` as the inside of a quoted DOT string.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn sanitize(name: &str) -> String {
    name.replace("::", "_")
        .replace(['.', '<', '>', ','], "_")
        .replace(['(', ')'], "")
}

fn classification_colours(c: FunctionClassification) -> (&'static str, &'static str) {
    match c {
        FunctionClassification::Integration => ("#c8e6c9", "#1b5e20"),
        FunctionClassification::Operation => ("#bbdefb", "#0d47a1"),
        FunctionClassification::Trivial => ("#f5f5f5", "#9e9e9e"),
        FunctionClassification::Violation => ("#ffcdd2", "#b71c1c"),
    }
}

fn node_id(name: &str) -> String {
    format!("\"{}\"", escape(&sanitize(name)))
}

fn format_node(n: &DotNode) -> String {
    let id = node_id(&n.id);
    let (color, fontcolor) = classification_colours(n.classification);
    format!(
        "    {id} [label=\"{}\\n{}\", fillcolor=\"{color}\", fontcolor=\"{fontcolor}\"];\n",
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
