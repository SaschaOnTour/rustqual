//! How the dot graph names nodes and draws calls and files. Which function
//! a call reaches is the analysis's (`FunctionRecord.callees`, see
//! `app/tests/pipeline/call_graph.rs`); the graph draws it by place.

use super::{data_with, labelled_edges, make_record, name_of, node_lines, render};
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::domain::{AnalysisFindings, FunctionPlace};
use crate::ports::Reporter;
use crate::report::dot::DotReporter;

/// `name` in `file`, its name at `line`.
fn at(name: &str, file: &str, line: usize) -> FunctionRecord {
    let mut f = make_record(name, FunctionClassification::Operation);
    f.file = file.into();
    f.line = line;
    f
}

/// The place of `f`'s name.
fn place_of(f: &FunctionRecord) -> FunctionPlace {
    FunctionPlace {
        file: f.file.clone(),
        line: f.line,
        column: f.column,
    }
}

/// An edge leads to the function at each place a call reaches, once
/// however often it is called; a place no function stands at draws none.
#[test]
fn an_edge_leads_to_each_place_a_call_reaches() {
    let callee = at("callee", "src/a.rs", 3);
    let mut caller = at("caller", "src/a.rs", 1);
    let nowhere = FunctionPlace {
        file: "src/a.rs".into(),
        line: 9,
        column: 0,
    };
    caller.callees = vec![place_of(&callee), place_of(&callee), nowhere];
    let out = render(vec![caller, callee]);
    assert_eq!(labelled_edges(&out), ["caller -> callee"], "{out}");
    assert_eq!(node_lines(&out).len(), 2, "{out}");
}

/// Two functions of one name in two files are two nodes, each with its own
/// values, and an edge leads to the one at the place a call reaches.
#[test]
fn same_named_functions_of_two_files_are_two_nodes_with_their_own_values() {
    let mut a = at("run", "src/a.rs", 1);
    a.parameter_count = 2;
    let mut b = at("run", "src/b.rs", 1);
    b.parameter_count = 3;
    let mut caller = at("main", "src/a.rs", 5);
    caller.callees = vec![place_of(&a)];
    let out = render(vec![a, b, caller]);
    let runs: Vec<(String, String)> = node_lines(&out)
        .into_iter()
        .filter(|(_, l)| name_of(l) == "run")
        .collect();
    assert_eq!(runs.len(), 2, "{out}");
    assert_ne!(runs[0].0, runs[1].0, "two ids: {out}");
    let a_run = runs
        .iter()
        .find(|(_, l)| l.contains("params 2"))
        .expect("a.rs's run");
    let edges: Vec<&str> = out.lines().filter(|l| l.contains("->")).collect();
    assert_eq!(edges.len(), 1, "{out}");
    assert!(edges[0].contains(&format!("-> {};", a_run.0)), "{out}");
}

/// Names that read alike once made safe for an id (`A::f`, `A_f`), and files
/// that do (`a.b.rs`, `a_b.rs`), are still two nodes.
#[test]
fn names_alike_after_sanitizing_are_two_nodes() {
    let colon = make_record("A::f", FunctionClassification::Operation);
    let underscore = make_record("A_f", FunctionClassification::Operation);
    let mut dotted = make_record("run", FunctionClassification::Operation);
    dotted.file = "src/a.b.rs".into();
    let mut plain = make_record("run", FunctionClassification::Operation);
    plain.file = "src/a_b.rs".into();
    let out = render(vec![colon, underscore, dotted, plain]);
    let ids: std::collections::HashSet<String> =
        node_lines(&out).into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 4, "{out}");
}

/// A file without functions still shows its length and its note: Graphviz
/// draws no empty cluster, so it gets a node, without edges.
#[test]
fn a_file_without_functions_is_drawn_with_its_length() {
    let mut data = data_with(vec![]);
    data.files = vec![crate::domain::analysis_data::FileRecord {
        file: "src/defs.rs".into(),
        production_lines: 9,
        length_limit: 10,
        nearly_full: true,
    }];
    let out = DotReporter.render(&AnalysisFindings::default(), &data);
    assert!(
        out.contains("label=\"src/defs.rs  9/10, nearly full\""),
        "{out}"
    );
    assert!(out.contains("label=\"no functions\""), "{out}");
    assert!(!out.contains("->"), "{out}");
}

#[test]
fn a_node_id_is_quoted() {
    let mut a = make_record("f", FunctionClassification::Operation);
    a.file = r#"src/we"ird.rs"#.into();
    let out = render(vec![a]);
    assert!(
        node_lines(&out).iter().all(|(id, _)| id.starts_with('"')),
        "{out}"
    );
}
