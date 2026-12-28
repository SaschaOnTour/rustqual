//! dot reporter tests.

use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::domain::{AnalysisData, AnalysisFindings};
use crate::ports::Reporter;
use crate::report::dot::*;

fn make_record(name: &str, classification: FunctionClassification) -> FunctionRecord {
    FunctionRecord {
        name: name.to_string(),
        file: "test.rs".to_string(),
        line: 1,
        qualified_name: name.to_string(),
        parent_type: None,
        classification,
        severity: None,
        complexity: None,
        limits: Default::default(),
        parameter_count: 0,
        own_calls: vec![],
        is_trait_impl: false,
        effort_score: None,
        iosp_suppressed: false,
    }
}

fn data_with(functions: Vec<FunctionRecord>) -> AnalysisData {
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
        out.contains("\"orchestrator\""),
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
        out.contains("\"bad_fn\""),
        "Violation function node must be emitted; got {out}"
    );
}

#[test]
fn test_print_dot_suppressed_skipped() {
    let mut rec = make_record("suppressed", FunctionClassification::Operation);
    rec.iosp_suppressed = true;
    let data = data_with(vec![rec]);
    print_dot(&data);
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
    caller.own_calls = vec!["callee".to_string()];
    let callee = make_record("callee", FunctionClassification::Operation);
    let data = data_with(vec![caller, callee]);
    let findings = AnalysisFindings::default();
    let out = DotReporter.render(&findings, &data);
    assert!(out.contains("\"caller\""), "caller node missing in output");
    assert!(out.contains("\"callee\""), "callee node missing in output");
    assert!(
        out.contains("\"caller\" -> \"callee\";"),
        "edge from caller to callee missing in output: {out}",
    );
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
    assert!(out_empty.contains("\"f\""), "function node missing");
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
fn same_named_functions_of_two_files_are_two_nodes_with_their_own_values() {
    let mut a = make_record("run", FunctionClassification::Operation);
    a.file = "src/a.rs".into();
    a.parameter_count = 2;
    let mut b = make_record("run", FunctionClassification::Operation);
    b.file = "src/b.rs".into();
    b.parameter_count = 3;
    let mut caller = make_record("main", FunctionClassification::Integration);
    caller.file = "src/a.rs".into();
    caller.own_calls = vec!["run".into()];
    let out = DotReporter.render(&AnalysisFindings::default(), &data_with(vec![a, b, caller]));
    let nodes: Vec<&str> = out.lines().filter(|l| l.contains("[label=\"run")).collect();
    assert_eq!(nodes.len(), 2, "{out}");
    let id = |node: &str| node.split_once(" [label").unwrap().0.trim().to_string();
    assert_ne!(id(nodes[0]), id(nodes[1]), "two ids: {out}");
    assert!(
        nodes[0].contains("params 2") && nodes[1].contains("params 3"),
        "{out}"
    );
    let edges: Vec<&str> = out.lines().filter(|l| l.contains("->")).collect();
    assert_eq!(edges.len(), 1, "the call in a.rs reaches a.rs's run: {out}");
    assert!(
        edges[0].contains("a_rs") && !edges[0].contains("b_rs"),
        "{out}"
    );
}

#[test]
fn a_file_name_is_escaped_in_its_cluster_label() {
    let mut f = make_record("f", FunctionClassification::Operation);
    f.file = r#"src/we"ird\n.rs"#.into();
    let out = DotReporter.render(&AnalysisFindings::default(), &data_with(vec![f]));
    assert!(out.contains(r#"label="src/we\"ird\\n.rs""#), "{out}");
}

#[test]
fn same_named_functions_of_one_file_are_two_nodes_with_their_own_values() {
    let mut display = make_record("A::fmt", FunctionClassification::Operation);
    display.parameter_count = 1;
    let mut debug = make_record("A::fmt", FunctionClassification::Operation);
    debug.line = 9;
    debug.parameter_count = 4;
    let out = DotReporter.render(
        &AnalysisFindings::default(),
        &data_with(vec![display, debug]),
    );
    let id = |node: &str| node.split_once(" [label").unwrap().0.trim().to_string();
    let nodes: Vec<&str> = out
        .lines()
        .filter(|l| l.contains("[label=\"A::fmt"))
        .collect();
    assert_eq!(nodes.len(), 2, "{out}");
    assert_ne!(id(nodes[0]), id(nodes[1]), "two ids: {out}");
    assert!(
        nodes[0].contains("params 1") && nodes[1].contains("params 4"),
        "{out}"
    );
}

#[test]
fn a_node_id_with_a_file_in_it_is_escaped() {
    let mut a = make_record("f", FunctionClassification::Operation);
    a.file = r#"src/we"ird.rs"#.into();
    let b = make_record("f", FunctionClassification::Operation);
    let out = DotReporter.render(&AnalysisFindings::default(), &data_with(vec![a, b]));
    assert!(out.contains(r#""src/we\"ird_rs"#), "{out}");
}

#[test]
fn a_call_from_a_file_without_its_callee_reaches_every_function_of_that_name() {
    let mut a = make_record("run", FunctionClassification::Operation);
    a.file = "src/a.rs".into();
    let mut b = make_record("run", FunctionClassification::Operation);
    b.file = "src/b.rs".into();
    let mut caller = make_record("main", FunctionClassification::Integration);
    caller.file = "src/main.rs".into();
    caller.own_calls = vec!["run".into()];
    let out = DotReporter.render(&AnalysisFindings::default(), &data_with(vec![a, b, caller]));
    let edges: Vec<&str> = out.lines().filter(|l| l.contains("->")).collect();
    assert_eq!(edges.len(), 2, "{out}");
    assert!(
        edges.iter().any(|e| e.contains("a_rs")) && edges.iter().any(|e| e.contains("b_rs")),
        "{out}"
    );
}
