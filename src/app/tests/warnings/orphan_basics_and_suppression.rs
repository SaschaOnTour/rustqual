use super::*;

#[test]
fn orphan_suppression_window_and_dimension_matching() {
    // An orphan is a marker with no matching in-window finding. The marker
    // (line 5) matches an SRP finding within ANNOTATION_WINDOW=3 lines that
    // shares its dimension; a wrong dimension still orphans.
    // (label, dims, finding_line, expected_orphans)
    use crate::findings::Dimension;
    let cases: &[(&str, &[Dimension], Option<usize>, usize)] = &[
        ("unmatched marker, no finding", &[Dimension::Srp], None, 1),
        ("in-window finding matches", &[Dimension::Srp], Some(8), 0),
        ("dimension mismatch orphans", &[Dimension::Dry], Some(7), 1),
    ];
    for (label, dims, finding_line, expected) in cases {
        assert_eq!(
            srp_orphan_count(dims, *finding_line),
            *expected,
            "case {label}"
        );
    }
}

/// Flag-style complexity metrics (cognitive / cyclomatic / length / nesting),
/// each over its threshold: `(label, sup_line, fn_line, metrics)`.
fn complexity_flag_cases() -> Vec<(&'static str, usize, usize, ComplexityMetrics)> {
    vec![
        (
            "cognitive",
            5,
            6,
            ComplexityMetrics {
                cognitive_complexity: 99,
                ..Default::default()
            },
        ),
        (
            "cyclomatic",
            5,
            6,
            ComplexityMetrics {
                cyclomatic_complexity: 99,
                ..Default::default()
            },
        ),
        (
            "function length",
            5,
            6,
            ComplexityMetrics {
                function_lines: 200,
                ..Default::default()
            },
        ),
        (
            "nesting",
            5,
            6,
            ComplexityMetrics {
                max_nesting: 10,
                ..Default::default()
            },
        ),
    ]
}

/// The remaining over-threshold metric kinds: unsafe blocks, unwrap count, and
/// a magic number. `(label, sup_line, fn_line, metrics)`.
fn complexity_metric_extra_cases() -> Vec<(&'static str, usize, usize, ComplexityMetrics)> {
    use crate::adapters::analyzers::iosp::MagicNumberOccurrence;
    vec![
        (
            "unsafe block",
            5,
            6,
            ComplexityMetrics {
                unsafe_blocks: 1,
                ..Default::default()
            },
        ),
        (
            "error handling unwrap",
            5,
            6,
            ComplexityMetrics {
                unwrap_count: 3,
                ..Default::default()
            },
        ),
        (
            // The marker attaches to the function (line 6); the magic literal
            // sits deeper in the body (line 12). The orphan position anchors at
            // the function line, so a marker on the function — not on the
            // literal — is the one that matches.
            "magic number",
            6,
            6,
            ComplexityMetrics {
                magic_numbers: vec![MagicNumberOccurrence {
                    line: 12,
                    value: "42".into(),
                }],
                ..Default::default()
            },
        ),
    ]
}

#[test]
fn suppressed_complexity_metric_over_threshold_is_not_orphan() {
    // A `qual:allow(complexity)` marker clears the matching *_warning flag, but
    // the orphan detector reads RAW metrics against config thresholds — when the
    // raw metric still exceeds threshold the marker matches a real (suppressed)
    // finding and must NOT be flagged orphan. Covers every complexity metric kind.
    let mut cases = complexity_flag_cases();
    cases.extend(complexity_metric_extra_cases());
    for (label, sup_line, fn_line, metrics) in &cases {
        let orphans = complexity_sup_orphans(*sup_line, *fn_line, metrics.clone());
        assert!(
            orphans.is_empty(),
            "case {label}: marker clearing a complexity flag must not be orphan, got {orphans:?}"
        );
    }
}

#[test]
fn suppressed_srp_param_over_threshold_is_not_orphan() {
    // A `// qual:allow(srp, max_parameters=7)` marker on a function with
    // 7 parameters: the warning is recorded as suppressed rather than
    // filtered out, so the orphan checker finds a matching SRP position.
    let findings = crate::domain::AnalysisFindings {
        srp: vec![make_srp_param_finding("src/x.rs", 6, true)],
        ..Default::default()
    };
    let orphans = marker_orphans(
        "src/x.rs",
        5,
        crate::findings::Dimension::Srp,
        crate::domain::SuppressionTarget::Metric {
            name: "max_parameters".into(),
            pin: 7.0,
        },
        findings,
    );
    assert!(
        orphans.is_empty(),
        "SRP param marker must match even on suppressed warnings, got: {orphans:?}"
    );
}

#[test]
fn coupling_marker_is_not_orphan_for_structural_coupling_finding() {
    // Structural binary checks (OI, SIT, DEH, IET) carry
    // `dimension == Coupling` and are line-anchored — a 5-line
    // coupling-marker window DOES suppress them. The orphan
    // checker must treat coupling-only markers as verifiable when a
    // line-anchored coupling position is available in the file.
    let findings = crate::domain::AnalysisFindings {
        coupling: vec![make_structural_coupling_finding("src/foo.rs", 12)],
        ..Default::default()
    };
    let orphans = marker_orphans(
        "src/foo.rs",
        10,
        crate::findings::Dimension::Coupling,
        crate::domain::SuppressionTarget::Boolean { name: "sit".into() },
        findings,
    );
    assert!(
        orphans.is_empty(),
        "coupling marker for a line-anchored structural finding must not be orphan, got: {orphans:?}"
    );
}

#[test]
fn a_structural_coupling_marker_whose_finding_is_gone_is_stale() {
    // `sit` is line-anchored like any function-level target: once the
    // finding is fixed and no other coupling finding is in the file, the
    // marker excuses nothing and is reported. Only the module-global
    // targets (fan-in/out, instability, sdp) have no position to check.
    let orphans = marker_orphans(
        "src/foo.rs",
        5,
        crate::findings::Dimension::Coupling,
        crate::domain::SuppressionTarget::Boolean { name: "sit".into() },
        Default::default(),
    );
    assert_eq!(orphans.len(), 1, "{orphans:?}");
}
