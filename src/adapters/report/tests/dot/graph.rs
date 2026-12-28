//! How the dot graph names nodes and draws calls and files.

use super::{data_with, labelled_edges, make_record, name_of, node_lines, render};
use crate::domain::analysis_data::{FunctionClassification, FunctionRecord};
use crate::domain::AnalysisFindings;
use crate::ports::Reporter;
use crate::report::dot::DotReporter;

/// The method `name` of `parent` (it takes `self`), calling `calls`.
fn method(parent: &str, name: &str, calls: &[&str]) -> FunctionRecord {
    let mut f = make_record(
        &format!("{parent}::{name}"),
        FunctionClassification::Operation,
    );
    f.name = name.into();
    f.parent_type = Some(parent.into());
    f.has_receiver = true;
    f.own_calls = calls.iter().map(|c| c.to_string()).collect();
    f
}

/// `f` placed in `file`.
fn in_file(mut f: FunctionRecord, file: &str) -> FunctionRecord {
    f.file = file.into();
    f
}

/// `Self::f` means the caller's own impl first, wherever it stands: not
/// the `f` of another impl of the type that happens to share the file.
#[test]
fn self_reaches_the_callers_own_impl_first() {
    let out = render(vec![
        in_file(method("G<u8>", "run", &["Self::f"]), "src/a.rs"),
        in_file(method("G<u16>", "f", &[]), "src/a.rs"),
        in_file(method("G<u8>", "f", &[]), "src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&out), ["G<u8>::run -> G<u8>::f"], "{out}");
}

/// Two types of one name in two modules: a method call keeps to the
/// caller's file among them. One type whose impls are split over two files
/// is still reached across them.
#[test]
fn types_of_one_name_in_two_files_are_told_apart_by_the_file() {
    let out = render(vec![
        in_file(method("A", "run", &[".f()"]), "src/a.rs"),
        in_file(method("A", "f", &[]), "src/a.rs"),
        in_file(method("A", "f", &[]), "src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&out).len(), 1, "{out}");
    assert!(out.contains("\"n0\" -> \"n1\""), "{out}");
    let split = render(vec![
        in_file(method("G", "run", &[".f()"]), "src/a.rs"),
        in_file(method("H", "f", &[]), "src/a.rs"),
        in_file(method("G", "f", &[]), "src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&split), ["G::run -> G::f"], "{split}");
}

/// A method call reaches only what takes `self`: an associated function of
/// the caller's type is no candidate for `b.f()`.
#[test]
fn a_method_call_reaches_only_what_takes_self() {
    let mut assoc = method("A", "f", &[]);
    assoc.has_receiver = false;
    let mut free = make_record("run", FunctionClassification::Operation);
    free.own_calls = vec![".f()".into()];
    let out = render(vec![
        method("A", "run", &[".f()"]),
        assoc,
        method("B", "f", &[]),
        free,
    ]);
    assert_eq!(
        labelled_edges(&out),
        ["A::run -> B::f", "run -> B::f"],
        "{out}"
    );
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

/// `Self::new()` names the caller's own type, and a call into a generic
/// `impl` is recorded without its arguments (`G::mk`, for `G<T>::mk`): both
/// reach their function.
#[test]
fn a_call_through_self_or_into_a_generic_impl_reaches_its_function() {
    let out = render(vec![
        method("A", "make", &["Self::new"]),
        method("A", "new", &[]),
        method("G<T>", "twice", &["G::mk", "Self::mk"]),
        method("G<T>", "mk", &[]),
    ]);
    assert_eq!(
        labelled_edges(&out),
        ["A::make -> A::new", "G<T>::twice -> G<T>::mk"],
        "{out}"
    );
}

/// Generic arguments are left out where a type's name ends, whatever they
/// hold (`fn() -> u8`, `{ N > 1 }`). Two impls of one generic type are one
/// type to a call, which names no arguments.
#[test]
fn generic_arguments_are_cut_where_the_type_name_ends() {
    let mut outside = make_record("outside", FunctionClassification::Operation);
    outside.file = "src/other.rs".into();
    outside.own_calls = vec!["W::mk".into(), "G::mk".into()];
    let out = render(vec![
        outside,
        method("W<fn () -> u8>", "mk", &[]),
        method("W<fn () -> u8>", "run", &["Self::mk"]),
        method("G<u8>", "mk", &[]),
        method("G<u16>", "mk", &[]),
    ]);
    assert_eq!(
        labelled_edges(&out),
        [
            "outside -> W<fn () -> u8>::mk",
            "outside -> G<u8>::mk",
            "outside -> G<u16>::mk",
            "W<fn () -> u8>::run -> W<fn () -> u8>::mk",
        ],
        "{out}"
    );
}

/// More of what a type's name may carry: a const block, a lifetime. A
/// method call keeps to the impl of the caller's own arguments first.
#[test]
fn a_const_block_or_a_lifetime_is_cut_too_and_a_method_call_keeps_to_its_impl() {
    let out = render(vec![
        method("W<{ N > 1 }>", "mk", &[]),
        method("W<{ N > 1 }>", "run", &["Self::mk"]),
        method("L<'a>", "mk", &[]),
        method("L<'a>", "run", &["L::mk"]),
        method("G<u8>", "mk", &[]),
        method("G<u8>", "run", &[".mk()"]),
        method("G<u16>", "mk", &[]),
    ]);
    assert_eq!(
        labelled_edges(&out),
        [
            "W<{ N > 1 }>::run -> W<{ N > 1 }>::mk",
            "L<'a>::run -> L<'a>::mk",
            "G<u8>::run -> G<u8>::mk",
        ],
        "{out}"
    );
}

/// A call through a module path (`a::B::mk()`) is recorded with it, the
/// method's type without: no edge. Known limit of a graph by names.
#[test]
fn a_call_through_a_module_path_draws_no_edge_known_limit() {
    let mut mk = make_record("B<T>::mk", FunctionClassification::Operation);
    mk.name = "mk".into();
    mk.parent_type = Some("B<T>".into());
    let mut caller = make_record("outside", FunctionClassification::Operation);
    caller.own_calls = vec!["a::B::mk".into()];
    assert!(labelled_edges(&render(vec![caller, mk])).is_empty());
}

/// `self.f()` is recorded as `.f()`: it reaches the method `f` of the
/// caller's type, not a node of its own.
#[test]
fn a_method_call_reaches_the_method_of_the_callers_type() {
    let mut run = method("A", "run", &[]);
    run.own_calls = vec![".f()".into()];
    let out = render(vec![run, method("A", "f", &[]), method("B", "f", &[])]);
    assert_eq!(labelled_edges(&out), ["A::run -> A::f"], "{out}");
    assert_eq!(node_lines(&out).len(), 3, "{out}");
}

/// A call to nothing the graph knows draws no node of its own.
#[test]
fn a_call_to_an_unknown_function_draws_no_node() {
    let mut caller = make_record("caller", FunctionClassification::Integration);
    caller.own_calls = vec!["nowhere".into()];
    let out = render(vec![caller]);
    assert!(labelled_edges(&out).is_empty(), "{out}");
    assert_eq!(node_lines(&out).len(), 1, "{out}");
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

#[test]
fn a_call_from_a_file_without_its_callee_reaches_every_function_of_that_name() {
    let mut a = make_record("run", FunctionClassification::Operation);
    a.file = "src/a.rs".into();
    let mut b = make_record("run", FunctionClassification::Operation);
    b.file = "src/b.rs".into();
    let mut caller = make_record("main", FunctionClassification::Integration);
    caller.file = "src/main.rs".into();
    caller.own_calls = vec!["run".into()];
    let out = render(vec![a, b, caller]);
    assert_eq!(
        labelled_edges(&out),
        ["main -> run", "main -> run"],
        "{out}"
    );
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
    assert!(runs.iter().any(|(_, l)| l.contains("params 3")), "{out}");
    let edges: Vec<&str> = out.lines().filter(|l| l.contains("->")).collect();
    assert_eq!(edges.len(), 1, "the call in a.rs reaches a.rs's run: {out}");
    assert!(edges[0].contains(&format!("-> {};", a_run.0)), "{out}");
}

/// A call through the caller's own type (`G::f`, not `Self::f`) means its
/// own impl first too, even with another impl's `f` in the same file.
#[test]
fn a_call_through_the_own_type_reaches_the_own_impl_first() {
    let out = render(vec![
        in_file(method("G<u8>", "run", &["G::f"]), "src/a.rs"),
        in_file(method("G<u16>", "f", &[]), "src/a.rs"),
        in_file(method("G<u8>", "f", &[]), "src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&out), ["G<u8>::run -> G<u8>::f"], "{out}");
}

/// A free function of one name in two files, called from a third: the
/// call cannot say which, so it reaches both; from one of the two files,
/// that file's.
#[test]
fn a_free_function_in_two_files_is_reached_by_its_file_or_both() {
    let helper = |file: &str| {
        in_file(
            make_record("helper", FunctionClassification::Operation),
            file,
        )
    };
    let caller = |file: &str| {
        let mut f = in_file(make_record("run", FunctionClassification::Operation), file);
        f.own_calls = vec!["helper".into()];
        f
    };
    let from_third = render(vec![
        caller("src/c.rs"),
        helper("src/a.rs"),
        helper("src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&from_third).len(), 2, "{from_third}");
    let from_one = render(vec![
        caller("src/a.rs"),
        helper("src/a.rs"),
        helper("src/b.rs"),
    ]);
    assert!(from_one.contains("\"n0\" -> \"n1\""), "{from_one}");
    assert_eq!(labelled_edges(&from_one).len(), 1, "{from_one}");
}

/// A trait's default method taking `self` is reached by a method call.
#[test]
fn a_method_call_reaches_a_default_method_of_a_trait() {
    let out = render(vec![
        method("A", "run", &[".describe()"]),
        method("Show", "describe", &[]),
    ]);
    assert_eq!(labelled_edges(&out), ["A::run -> Show::describe"], "{out}");
}

/// A call naming the type's arguments reaches the function of those
/// arguments, not the caller's own impl.
#[test]
fn a_call_with_type_arguments_reaches_that_specialisation() {
    let out = render(vec![
        in_file(method("G<u8>", "f", &[]), "src/a.rs"),
        in_file(method("G<u8>", "run", &["G<u16>::f"]), "src/b.rs"),
        in_file(method("G<u16>", "f", &[]), "src/b.rs"),
    ]);
    assert_eq!(labelled_edges(&out), ["G<u8>::run -> G<u16>::f"], "{out}");
}

/// A call naming the type's arguments still reaches a generic impl it is
/// one of (`G::<u8>::make` → `G<T>::make`), where no impl of those very
/// arguments has the function.
#[test]
fn a_call_with_type_arguments_reaches_a_generic_impl() {
    let mut run = make_record("run", FunctionClassification::Operation);
    run.own_calls = vec!["G<u8>::make".into()];
    let out = render(vec![run, method("G<T>", "make", &[])]);
    assert_eq!(labelled_edges(&out), ["run -> G<T>::make"], "{out}");
}
