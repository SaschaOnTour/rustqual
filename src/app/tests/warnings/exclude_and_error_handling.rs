use super::*;

#[test]
fn test_exclude_test_violations_reclassifies() {
    let mut fa = make_func_with_metrics(ComplexityMetrics::default());
    fa.is_test = true;
    fa.classification = Classification::Violation {
        has_logic: true,
        has_own_calls: true,
        logic_locations: vec![],
        call_locations: vec![],
    };
    fa.severity = Some(crate::adapters::analyzers::iosp::Severity::Low);
    fa.effort_score = Some(3.0);
    let mut results = vec![fa];
    exclude_test_violations(&mut results);
    assert_eq!(results[0].classification, Classification::Trivial);
    assert!(results[0].severity.is_none());
    assert!(results[0].effort_score.is_none());
}

#[test]
fn test_exclude_test_violations_keeps_non_test() {
    let mut fa = make_func_with_metrics(ComplexityMetrics::default());
    fa.is_test = false;
    fa.classification = Classification::Violation {
        has_logic: true,
        has_own_calls: true,
        logic_locations: vec![],
        call_locations: vec![],
    };
    let mut results = vec![fa];
    exclude_test_violations(&mut results);
    assert!(matches!(
        results[0].classification,
        Classification::Violation { .. }
    ));
}

// ── error handling skipped for tests ─────────────────────────

/// Assert whether a default-config run flags error handling on a function with
/// `metrics`, on both the function flag and the summary counter.
fn assert_error_handling(metrics: ComplexityMetrics, is_test: bool, flagged: bool) {
    let mut fa = make_func_with_metrics(metrics);
    fa.is_test = is_test;
    let (func, summary) = apply_warnings(fa, &Config::default(), &HashMap::new());
    assert_eq!(func.error_handling_warning, flagged);
    assert_eq!(summary.error_handling_warnings, usize::from(flagged));
}

#[test]
fn test_error_handling_skipped_for_test_fn() {
    let metrics = ComplexityMetrics {
        unwrap_count: 3,
        ..Default::default()
    };
    assert_error_handling(metrics, true, false);
}

#[test]
fn test_error_handling_flagged_for_non_test_fn() {
    let metrics = ComplexityMetrics {
        unwrap_count: 1,
        ..Default::default()
    };
    assert_error_handling(metrics, false, true);
}

#[test]
fn test_error_handling_flagged_for_lone_panic() {
    // A non-test fn whose only error-handling signal is a `panic!` (unwrap = 0)
    // is still flagged. With unwrap = 0 the `unwrap_count + panic_count` term in
    // `has_error_handling_issue` is `0 + 1`; a `+`→`-` mutation underflows (usize
    // panic) and a `+`→`*` collapses it to 0 — both caught by this assertion,
    // complementing the unwrap-led case above.
    let metrics = ComplexityMetrics {
        panic_count: 1,
        ..Default::default()
    };
    assert_error_handling(metrics, false, true);
}

#[test]
fn test_unsafe_suppressed_by_allow_annotation() {
    let config = Config::default();
    let mut summary = Summary::default();
    let mut fa = make_func_with_metrics(ComplexityMetrics {
        unsafe_blocks: 1,
        ..Default::default()
    });
    fa.line = 5;
    let mut results = vec![fa];

    // qual:allow(unsafe) on line 4 (one line before fn at line 5)
    let unsafe_lines: MarkerLines = [(
        "test.rs".to_string(),
        vec![crate::report::test_support::marker_above(4)],
    )]
    .into();

    apply_extended_warnings(
        &mut results,
        &config,
        &mut summary,
        &unsafe_lines,
        &HashMap::new(),
    );
    assert!(
        !results[0].unsafe_warning,
        "qual:allow(unsafe) should suppress unsafe warning"
    );
    assert_eq!(summary.unsafe_warnings, 0);
}

#[test]
fn test_unsafe_without_allow_still_warned() {
    let config = Config::default();
    let mut summary = Summary::default();
    let mut results = vec![make_func_with_metrics(ComplexityMetrics {
        unsafe_blocks: 1,
        ..Default::default()
    })];

    apply_extended_warnings(
        &mut results,
        &config,
        &mut summary,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(
        results[0].unsafe_warning,
        "Without annotation, unsafe should still warn"
    );
    assert_eq!(summary.unsafe_warnings, 1);
}
