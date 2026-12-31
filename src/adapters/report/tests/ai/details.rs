//! AI detail-formatter edge cases: the partner-location filters in
//! `dry_category_detail` (self-link exclusion by the place's index) and
//! the `independent_clusters > max` cluster clause in `srp_category_detail`.
use super::*;

fn dry_detail(f: DryFinding) -> String {
    let config = Config::default();
    let rows = make_reporter(&config).build_dry(&[f]);
    let entries: Vec<Value> = rows.into_iter().map(format_dry_entry).collect();
    entries[0]["detail"].as_str().unwrap().to_string()
}

fn dry_common() -> Finding {
    Finding {
        file: "src/a.rs".into(),
        line: 10,
        column: None,
        rule_id: "r".into(),
        message: "x".into(),
        severity: crate::domain::Severity::Medium,
        suppressed: false,
    }
}

/// The function named at `file:line`, column 7. The finding is reported for
/// the first participant.
fn named_at(file: &str, line: usize) -> crate::domain::FunctionPlace {
    crate::domain::FunctionPlace::new(file, line, 7)
}

fn participant(file: &str, line: usize) -> DuplicateParticipant {
    DuplicateParticipant {
        function_at: named_at(file, line),
        function_name: "p".into(),
        file: file.into(),
        line,
        side: None,
    }
}

/// A fragment at `file:line`, in the function named at that place.
fn frag_participant(file: &str, line: usize) -> crate::domain::findings::FragmentParticipant {
    crate::domain::findings::FragmentParticipant {
        function_at: named_at(file, line),
        function_name: "p".into(),
        file: file.into(),
        line,
        column: 0,
        end_line: line + 3,
        used_markers: vec![],
    }
}

#[test]
fn duplicate_keeps_same_file_different_line_partner() {
    // A partner in the SAME file but a different line is a real partner; the
    // self-link (its own function) is excluded.
    let detail = dry_detail(DryFinding {
        common: dry_common(),
        kind: DryFindingKind::DuplicateExact,
        details: DryFindingDetails::Duplicate {
            member: crate::domain::findings::GroupMember { id: 0, index: 0 },
            participants: vec![participant("src/a.rs", 10), participant("src/a.rs", 99)].into(),
            similarity: None,
        },
    });
    assert!(
        detail.contains("src/a.rs:99"),
        "same-file partner kept: {detail}"
    );
    assert_eq!(detail.matches("src/a.rs:10").count(), 0, "{detail}");
}

#[test]
fn duplicate_keeps_a_partner_on_its_own_line() {
    // Twins on one line: the other function is a partner, though file and
    // line are the finding's own.
    let mut twin = participant("src/a.rs", 10);
    twin.function_at.column = 40;
    let detail = dry_detail(DryFinding {
        common: dry_common(),
        kind: DryFindingKind::DuplicateExact,
        details: DryFindingDetails::Duplicate {
            member: crate::domain::findings::GroupMember { id: 0, index: 0 },
            participants: vec![participant("src/a.rs", 10), twin].into(),
            similarity: None,
        },
    });
    assert_eq!(detail, "exact with p (src/a.rs:10:41)", "{detail}");
}

#[test]
fn fragment_keeps_a_partner_in_its_own_function() {
    // Two places of one fragment in one function share the function and
    // differ in line: the other line is a partner.
    let mut later = frag_participant("src/a.rs", 10);
    later.line = 30;
    let detail = dry_detail(DryFinding {
        common: dry_common(),
        kind: DryFindingKind::Fragment,
        details: DryFindingDetails::Fragment {
            member: crate::domain::findings::GroupMember { id: 0, index: 0 },
            participants: vec![frag_participant("src/a.rs", 10), later].into(),
            statement_count: 4,
        },
    });
    assert_eq!(detail, "4 stmts also in p (src/a.rs:30:1)", "{detail}");
}

#[test]
fn fragment_excludes_self_and_keeps_other_partners() {
    // Fragment partner filter: self (a.rs:10) excluded, same-file-other-line
    // (a.rs:99) and other-file (b.rs:20) kept.
    let detail = dry_detail(DryFinding {
        common: dry_common(),
        kind: DryFindingKind::Fragment,
        details: DryFindingDetails::Fragment {
            member: crate::domain::findings::GroupMember { id: 0, index: 0 },
            participants: vec![
                frag_participant("src/a.rs", 10),
                frag_participant("src/a.rs", 99),
                frag_participant("src/b.rs", 20),
            ]
            .into(),
            statement_count: 4,
        },
    });
    assert!(
        detail.contains("src/a.rs:99"),
        "same-file partner kept: {detail}"
    );
    assert!(
        detail.contains("src/b.rs:20"),
        "other-file partner kept: {detail}"
    );
    assert!(
        !detail.contains("src/a.rs:10"),
        "self-link excluded: {detail}"
    );
}

#[test]
fn srp_module_cluster_clause_pins_greater_than_max() {
    let mut config = Config::default();
    config.srp.max_independent_clusters = 2;
    let module = |clusters: usize| SrpFinding {
        function: None,
        common: Finding {
            file: "m.rs".into(),
            line: 1,
            column: None,
            rule_id: "srp/module".into(),
            message: "x".into(),
            severity: crate::domain::Severity::Medium,
            suppressed: false,
        },
        kind: SrpFindingKind::ModuleLength,
        details: SrpFindingDetails::ModuleLength {
            module: "m".into(),
            production_lines: 900,
            length_limit: 300,
            independent_clusters: clusters,
            cluster_names: vec![],
            length_score: 0.0,
        },
    };
    let detail = |clusters| {
        let rows = make_reporter(&config).build_srp(&[module(clusters)]);
        let entries: Vec<Value> = rows
            .into_iter()
            .map(|r| format_srp_entry(r, &config))
            .collect();
        entries[0]["detail"].as_str().unwrap().to_string()
    };
    assert!(
        detail(3).contains("independent clusters"),
        "3 > 2 → clause shown"
    );
    assert!(
        !detail(2).contains("independent clusters"),
        "2 not > 2 → clause hidden (pins `>` vs `>=`)"
    );
}
