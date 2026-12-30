//! `apply_file_suppressions` (IOSP proximity window = 3) and
//! `apply_recursive_annotations` (drop self-calls). Fixtures place a
//! suppression at a window boundary / wrong dimension, and a recursive marker
//! over a function whose own-calls include its own name & qualified name.
use super::*;
use crate::adapters::analyzers::iosp::ComplexityMetrics;
use crate::app::recursion::apply_recursive_annotations;
use crate::findings::{Dimension, Suppression};

/// Whether a function at `fa_line` is excused for IOSP by a single
/// suppression at `sup_line` covering `dim`.
fn file_suppressed(fa_line: usize, sup_line: usize, dim: Dimension) -> bool {
    let mut fa = make_func_with_metrics(ComplexityMetrics::default());
    fa.line = fa_line;
    let sup = Suppression {
        spot: crate::domain::MarkerSpot::at(sup_line),
        dimensions: vec![dim],
        reason: None,
        target: None,
    };
    apply_file_suppressions(&mut fa, &[sup]);
    fa.iosp_suppressed
}

#[test]
fn iosp_suppression_on_same_line_suppresses_iosp() {
    // Kills the outer `||`→`&&` and the `is_adjacent && covers_iosp` conjunction.
    assert!(file_suppressed(5, 5, Dimension::Iosp));
}

#[test]
fn a_marker_of_another_dimension_does_not_excuse_iosp() {
    assert!(!file_suppressed(5, 5, Dimension::Complexity));
}

#[test]
fn suppression_at_window_edge_applies() {
    // diff 3 == window → adjacent.
    assert!(file_suppressed(5, 2, Dimension::Iosp));
}

#[test]
fn suppression_just_outside_window_does_not_apply() {
    // fa.line 6, sup.line 2 → diff 4 > window 3 → not adjacent. Guards the
    // `fa.line - s.line` subtraction (a `/` gives 6/2=3 ≤ 3 and would apply).
    assert!(!file_suppressed(6, 2, Dimension::Iosp));
}

#[test]
fn suppression_below_function_does_not_apply() {
    // sup.line 5 > fa.line 2 → not adjacent (and the `&&` short-circuits before
    // the subtraction underflows).
    assert!(!file_suppressed(2, 5, Dimension::Iosp));
}

#[test]
fn recursive_annotation_drops_self_calls_only() {
    // A `qual:recursive`-marked method `Foo::f` keeps only the call that is
    // not itself: `Self::f` and `Foo::f` are, `other` is not.
    let mut fa = make_func_with_metrics(ComplexityMetrics::default());
    fa.name = "f".to_string();
    fa.qualified_name = "Foo::f".to_string();
    fa.parent_type = Some("Foo".to_string());
    fa.line = 7;
    fa.own_calls = vec![
        "Self::f".to_string(),
        "Foo::f".to_string(),
        "other".to_string(),
    ];
    let recursive_lines: MarkerLines = [(
        "test.rs".to_string(),
        vec![crate::report::test_support::marker_above(7)],
    )]
    .into();
    let modules = crate::adapters::shared::reachability::ModulePlaces::default();
    let mut calls = crate::app::call_targets::CallTargets::of(
        std::slice::from_ref(&fa),
        &modules,
        Default::default(),
    );
    apply_recursive_annotations(std::slice::from_mut(&mut fa), &recursive_lines, &mut calls);
    assert_eq!(fa.own_calls, vec!["other".to_string()]);
}
