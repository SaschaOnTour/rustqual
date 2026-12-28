//! A module named only `utils`, `misc` or `part2` is reported (SRP-004), can
//! be excused by name, and the excuse is reported once the name has a topic.
use super::measured_values::run;
use crate::config::Config;
use crate::domain::findings::{SrpFindingDetails, SrpFindingKind};
use crate::report::AnalysisResult;

const CODE: &str = "pub fn used() -> u8 { 1 }\n";

fn topicless(result: &AnalysisResult) -> Vec<(String, bool)> {
    let srp = result.findings.srp.iter();
    srp.filter(|f| f.kind == SrpFindingKind::TopiclessName)
        .map(|f| match &f.details {
            SrpFindingDetails::TopiclessName { module } => (module.clone(), f.common.suppressed),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_module_without_a_topic_is_reported_and_counted() {
    let files = [
        ("src/lib.rs", ""),
        ("src/utils.rs", CODE),
        ("src/parser.rs", CODE),
    ];
    let result = run(&Config::default(), &files);
    assert_eq!(topicless(&result), [("utils".to_string(), false)]);
    let finding = result
        .findings
        .srp
        .iter()
        .find(|f| f.kind == SrpFindingKind::TopiclessName);
    assert_eq!(finding.unwrap().common.file, "src/utils.rs");
    assert_eq!(result.summary.srp_name_warnings, 1);
}

#[test]
fn a_marker_excuses_the_name_and_goes_stale_with_a_topic() {
    let marked = format!("// qual:allow(srp, topicless_name) reason: \"x\"\n{CODE}");
    let result = run(
        &Config::default(),
        &[("src/lib.rs", ""), ("src/utils.rs", &marked)],
    );
    assert_eq!(topicless(&result), [("utils".to_string(), true)]);
    assert!(result.findings.orphan_suppressions.is_empty());
    assert_eq!(result.summary.srp_name_warnings, 0);
    let result = run(
        &Config::default(),
        &[("src/lib.rs", ""), ("src/parser.rs", &marked)],
    );
    assert_eq!(result.findings.orphan_suppressions.len(), 1);
}

#[test]
fn srp_switched_off_reports_no_name() {
    let mut config = Config::default();
    config.srp.enabled = false;
    let result = run(&config, &[("src/lib.rs", ""), ("src/utils.rs", CODE)]);
    assert!(topicless(&result).is_empty());
}
