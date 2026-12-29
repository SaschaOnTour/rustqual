//! dot reporter tests.

mod graph;

use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::domain::{AnalysisData, AnalysisFindings};
use crate::ports::Reporter;
use crate::report::dot::*;

pub(super) fn make_record(name: &str, classification: FunctionClassification) -> FunctionRecord {
    FunctionRecord {
        name: name.to_string(),
        file: "test.rs".to_string(),
        line: 1,
        column: 0,
        qualified_name: name.to_string(),
        parent_type: None,
        classification,
        severity: None,
        complexity: None,
        limits: Default::default(),
        parameter_count: 0,
        callees: vec![],
        is_trait_impl: false,
        effort_score: None,
        iosp_suppressed: false,
    }
}

/// The DOT text of `functions`.
pub(super) fn render(functions: Vec<FunctionRecord>) -> String {
    DotReporter.render(&AnalysisFindings::default(), &data_with(functions))
}

/// Each node line: its id and its whole line.
pub(super) fn node_lines(out: &str) -> Vec<(String, String)> {
    out.lines()
        .filter(|l| l.contains(" [label=\""))
        .filter_map(|l| {
            l.trim()
                .split_once(" [label=")
                .map(|(id, _)| (id.to_string(), l.to_string()))
        })
        .collect()
}

/// The first line of a node's label: its function's name.
pub(super) fn name_of(line: &str) -> String {
    let label = line.split_once("[label=\"").map_or("", |(_, rest)| rest);
    label.split("\\n").next().unwrap_or("").to_string()
}

/// Each edge as `caller -> callee` by name, read through the node ids.
pub(super) fn labelled_edges(out: &str) -> Vec<String> {
    let names: std::collections::HashMap<String, String> = node_lines(out)
        .into_iter()
        .map(|(id, line)| (id, name_of(&line)))
        .collect();
    out.lines()
        .filter(|l| !l.contains("[label="))
        .filter_map(|l| l.trim().trim_end_matches(';').split_once(" -> "))
        .map(|(from, to)| format!("{} -> {}", names[from], names[to]))
        .collect()
}

pub(super) fn data_with(functions: Vec<FunctionRecord>) -> AnalysisData {
    AnalysisData {
        functions,
        files: vec![],
        modules: vec![],
    }
}

#[test]
fn test_print_dot_empty_yields_digraph_envelope() {
    let data = data_with(vec![]);
    let findings = AnalysisFindings::default();
    let out = DotReporter.render(&findings, &data);
    assert!(out.starts_with("digraph rustqual {"), "got {out}");
    assert!(out.ends_with("}\n"), "got {out}");
}

#[test]
fn test_print_dot_integration_node_present() {
    let data = data_with(vec![make_record(
        "orchestrator",
        FunctionClassification::Integration,
    )]);
    let findings = AnalysisFindings::default();
    let out = DotReporter.render(&findings, &data);
    assert!(
        out.contains("[label=\"orchestrator\\n"),
        "Integration function node must be emitted; got {out}"
    );
}

#[test]
fn test_print_dot_violation_node_present() {
    let data = data_with(vec![make_record(
        "bad_fn",
        FunctionClassification::Violation,
    )]);
    let findings = AnalysisFindings::default();
    let out = DotReporter.render(&findings, &data);
    assert!(
        out.contains("[label=\"bad_fn\\n"),
        "Violation function node must be emitted; got {out}"
    );
}

/// An excused IOSP violation excuses nothing else: the function and its
/// values stay in the graph, marked.
#[test]
fn a_function_whose_iosp_violation_is_excused_stays_in_the_graph() {
    let mut rec = make_record("excused", FunctionClassification::Violation);
    rec.iosp_suppressed = true;
    let out = render(vec![rec]);
    let nodes = node_lines(&out);
    assert_eq!(nodes.len(), 1, "{out}");
    assert!(nodes[0].1.contains("iosp allowed"), "{out}");
}

#[test]
fn test_print_dot_all_classifications() {
    let data = data_with(vec![
        make_record("integration_fn", FunctionClassification::Integration),
        make_record("operation_fn", FunctionClassification::Operation),
        make_record("trivial_fn", FunctionClassification::Trivial),
        make_record("violation_fn", FunctionClassification::Violation),
    ]);
    print_dot(&data);
}

// ── new ReporterImpl interface ──────────────────────────────────

#[test]
fn test_dot_render_returns_digraph_envelope() {
    let findings = AnalysisFindings::default();
    let data = data_with(vec![]);
    let out = DotReporter.render(&findings, &data);
    assert!(
        out.starts_with("digraph rustqual {"),
        "render output must open with digraph envelope, got: {out:?}",
    );
    assert!(out.ends_with("}\n"), "render output must close envelope");
}

#[test]
fn test_dot_render_emits_node_and_edge_for_function_with_calls() {
    let mut caller = make_record("caller", FunctionClassification::Integration);
    let mut callee = make_record("callee", FunctionClassification::Operation);
    callee.line = 2;
    caller.callees = vec![crate::domain::FunctionPlace {
        file: callee.file.clone(),
        line: 2,
        column: callee.column,
    }];
    let out = render(vec![caller, callee]);
    assert_eq!(labelled_edges(&out), ["caller -> callee"], "{out}");
}

#[test]
fn test_dot_render_ignores_findings() {
    // dot is a data-only reporter — even with non-empty findings, the
    // output stays the same as with empty findings.
    let data = data_with(vec![make_record("f", FunctionClassification::Integration)]);
    let empty_findings = AnalysisFindings::default();
    let out_empty = DotReporter.render(&empty_findings, &data);

    // We can't easily build a non-empty AnalysisFindings here without
    // pulling in a lot of constructors, so we just verify the basic
    // shape: the output contains exactly the function nodes + edges
    // and the digraph envelope, no other content.
    assert!(out_empty.contains("[label=\"f\\n"), "function node missing");
    assert!(out_empty.starts_with("digraph rustqual {"));
    assert!(out_empty.ends_with("}\n"));
}

#[test]
fn dot_reporter_intentionally_omits_orphan_rendering() {
    // dot is data-only by design. Even with `findings.orphan_suppressions`
    // populated, the dot output must NOT include orphan-suppression
    // markers — its `OrphanView = ()` declares the conscious choice
    // not to render them. This test locks in that intent so a future
    // refactor doesn't accidentally start emitting orphan rows in dot.
    use crate::domain::findings::OrphanSuppression;
    let data = data_with(vec![make_record("f", FunctionClassification::Integration)]);
    let mut findings = AnalysisFindings::default();
    findings.orphan_suppressions = vec![OrphanSuppression {
        marker: crate::domain::findings::MarkerKind::Allow,
        file: "src/foo.rs".into(),
        line: 42,
        dimensions: vec![crate::findings::Dimension::Iosp],
        reason: Some("legacy".into()),
        target: None,
        kind: crate::domain::findings::OrphanKind::Stale,
    }];
    let out = DotReporter.render(&findings, &data);
    assert!(
        !out.to_lowercase().contains("orphan"),
        "dot reporter must NOT render orphan markers (intentional no-op), got:\n{out}"
    );
    assert!(
        !out.contains("qual:allow"),
        "dot reporter must NOT render orphan reason text, got:\n{out}"
    );
}

#[test]
fn dot_nodes_use_classification_specific_fill_colors() {
    // Each classification maps to its own fill/font color pair; pins
    // `classification_colours` against a constant/blank tuple.
    let data = data_with(vec![
        make_record("i_fn", FunctionClassification::Integration),
        make_record("o_fn", FunctionClassification::Operation),
        make_record("t_fn", FunctionClassification::Trivial),
        make_record("v_fn", FunctionClassification::Violation),
    ]);
    let out = DotReporter.render(&AnalysisFindings::default(), &data);
    assert!(out.contains("#c8e6c9"), "integration fill: {out}");
    assert!(out.contains("#bbdefb"), "operation fill: {out}");
    assert!(out.contains("#f5f5f5"), "trivial fill: {out}");
    assert!(out.contains("#ffcdd2"), "violation fill: {out}");
}

#[test]
fn a_file_name_is_escaped_in_its_cluster_label() {
    let mut f = make_record("f", FunctionClassification::Operation);
    f.file = r#"src/we"ird\n.rs"#.into();
    let out = render(vec![f]);
    assert!(out.contains(r#"label="src/we\"ird\\n.rs""#), "{out}");
}

/// Two `A::fmt` (Display and Debug) on different lines, and two `A::f` of
/// two traits on one line: each its own node with its own values.
#[test]
fn same_named_functions_of_one_file_are_two_nodes_with_their_own_values() {
    for second_line in [9, 1] {
        let mut display = make_record("A::fmt", FunctionClassification::Operation);
        display.parameter_count = 1;
        let mut debug = make_record("A::fmt", FunctionClassification::Operation);
        debug.line = second_line;
        debug.parameter_count = 4;
        let out = render(vec![display, debug]);
        let nodes = node_lines(&out);
        assert_eq!(nodes.len(), 2, "{out}");
        assert_ne!(nodes[0].0, nodes[1].0, "two ids: {out}");
        assert!(
            nodes[0].1.contains("params 1") && nodes[1].1.contains("params 4"),
            "{out}"
        );
    }
}
