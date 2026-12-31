//! An unread field in every output: its own category, rule and count.

use super::ai::build_ai_value;
use super::json::json_value;
use crate::adapters::report::text::summary::push_inline_locations;
use crate::config::Config;
use crate::domain::findings::{DryFinding, DryFindingDetails, DryFindingKind};
use crate::domain::{AnalysisData, AnalysisFindings, Finding, Severity};
use crate::ports::Reporter;
use crate::report::findings_list::collect_all_findings;
use crate::report::github::render_summary_annotation;
use crate::report::html::HtmlReporter;
use crate::report::sarif::build_sarif_value;
use crate::report::{AnalysisResult, Summary};

fn one(kind: DryFindingKind) -> AnalysisResult {
    let finding = DryFinding {
        common: Finding {
            file: "lib.rs".into(),
            line: 3,
            column: None,
            rule_id: "dry/unread_field".into(),
            message: "S.x".into(),
            severity: Severity::Medium,
            suppressed: false,
        },
        kind,
        details: DryFindingDetails::DeadType {
            name: "S.x".into(),
            item: "field",
            suggestion: "never read (look here); remove it".into(),
            hint: " (look here)",
        },
    };
    AnalysisResult {
        results: vec![],
        summary: Summary {
            unread_field_warnings: 1,
            ..Summary::default()
        },
        findings: AnalysisFindings {
            dry: vec![finding],
            ..Default::default()
        },
        data: AnalysisData::default(),
    }
}

#[test]
fn an_unread_field_is_one_in_every_output() {
    for (kind, in_json, detail) in [
        (
            DryFindingKind::FieldUnread,
            "unread_field",
            "S.x (look here)",
        ),
        (
            DryFindingKind::FieldTestOnly,
            "test_only_field",
            "testonly S.x (look here)",
        ),
    ] {
        let analysis = one(kind);
        let listed = &collect_all_findings(&analysis)[0];
        assert_eq!(
            (listed.category, listed.detail.as_str()),
            ("UNREAD_FIELD", detail)
        );
        let json = json_value(&analysis);
        assert_eq!(json["dead_types"][0]["name"], "S.x");
        assert_eq!(json["dead_types"][0]["item"], "field");
        assert_eq!(json["dead_types"][0]["kind"], in_json);
        assert_eq!(json["summary"]["unread_field_warnings"], 1);
        let sarif = build_sarif_value(&analysis);
        assert_eq!(sarif["runs"][0]["results"][0]["ruleId"], "DRY-007");
        let ai = build_ai_value(&analysis, &Config::default()).to_string();
        assert!(ai.contains("\"unread_field\""), "{ai}");
    }
}

/// Whoever reads only the output must see that names decided.
#[test]
fn an_index_that_is_not_used_is_said_in_every_output() {
    for not_used in [true, false] {
        let mut analysis = one(DryFindingKind::FieldUnread);
        analysis.summary.index_not_used = not_used;
        let json = json_value(&analysis);
        assert_eq!(json["summary"]["index_not_used"], not_used);
        let ai = build_ai_value(&analysis, &Config::default());
        assert_eq!(ai["index_not_used"].as_bool(), not_used.then_some(true));
        let sarif = build_sarif_value(&analysis);
        let said = &sarif["runs"][0]["invocations"][0]["toolExecutionNotifications"][0];
        assert_eq!(said["level"] == "warning", not_used, "{said}");
        let github = render_summary_annotation(&analysis.summary);
        assert_eq!(
            github.contains("::warning::The SCIP index is not used"),
            not_used
        );
        let html = HtmlReporter {
            summary: &analysis.summary,
        };
        let html = html.render(&analysis.findings, &analysis.data);
        assert_eq!(html.contains("index not used"), not_used);
    }
}

/// A type or a field stands in no function.
#[test]
fn the_summary_puts_nothing_in_front_of_a_field() {
    let analysis = one(DryFindingKind::FieldUnread);
    let listed = collect_all_findings(&analysis);
    let mut out = String::new();
    push_inline_locations(&mut out, "DRY", &listed);
    assert!(out.contains("lib.rs:3 (S.x (look here))"), "{out}");
}
