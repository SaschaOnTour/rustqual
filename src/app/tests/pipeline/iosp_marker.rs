//! `qual:allow(iosp)` excuses the IOSP violation and nothing else.

use super::test_dir;
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::Finding;
use crate::report::AnalysisResult;

/// A violation of IOSP with too many parameters, an `unwrap` and a number,
/// which no test runs. The first line is the marker or a plain comment.
const CODE: &str = "MARK
pub fn f(a: bool, b: u8, c: u8, d: u8, e: u8, g: u8) -> u8 {
    if a { f(false, b, c, d, e, g); }
    std::fs::read(\"x\").unwrap();
    61
}
";

/// No test ran `f` or its branch.
const REPORT: &str = r#"{"data":[{"files":[{"filename":"src/lib.rs","segments":[[2,1,0,true,true,false],[3,1,0,true,true,false],[4,1,0,true,true,false],[5,1,0,true,true,false]]}],"functions":[{"name":"probe::f","count":0,"filenames":["src/lib.rs"],"regions":[[2,1,6,2,0,0,0,0]]}]}]}"#;

fn analysed_with(first_line: &str) -> AnalysisResult {
    let dir = test_dir();
    let report = dir.path().join("coverage.json");
    std::fs::write(&report, REPORT).unwrap();
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(report.display().to_string());
    config.read_coverage();
    let code = CODE.replace("MARK", first_line);
    let parsed = vec![(
        "src/lib.rs".to_string(),
        code.clone(),
        syn::parse_file(&code).unwrap(),
    )];
    run_analysis(parsed, &config)
}

/// Every open finding outside IOSP, as rule and line.
fn open_elsewhere(result: &AnalysisResult) -> Vec<(String, usize)> {
    let f = &result.findings;
    let commons: Vec<&Finding> = (f.complexity.iter().map(|x| &x.common))
        .chain(f.dry.iter().map(|x| &x.common))
        .chain(f.srp.iter().map(|x| &x.common))
        .chain(f.test_quality.iter().map(|x| &x.common))
        .chain(f.architecture.iter().map(|x| &x.common))
        .collect();
    let mut open: Vec<(String, usize)> = commons
        .into_iter()
        .filter(|c| !c.suppressed)
        .map(|c| (c.rule_id.clone(), c.line))
        .collect();
    open.sort();
    open
}

#[test]
fn a_marker_for_iosp_takes_away_the_violation_and_nothing_else() {
    let (plain, marked) = (
        analysed_with("// note"),
        analysed_with("// qual:allow(iosp)"),
    );
    let found = open_elsewhere(&plain);
    let rules: Vec<&str> = found.iter().map(|(rule, _)| rule.as_str()).collect();
    for rule in [
        "error_handling",
        "magic_number",
        "parameter_count",
        "uncovered",
        "untested_logic",
    ] {
        assert!(
            rules.iter().any(|r| r.contains(rule)),
            "{rule} missing: {found:?}"
        );
    }
    assert_eq!(plain.summary.violations, 1);
    assert_eq!(marked.summary.violations, 0);
    assert_eq!(open_elsewhere(&marked), found);
    let total = |r: &AnalysisResult| r.summary.total_findings();
    assert_eq!(total(&plain), total(&marked) + 1);
    assert!(marked.findings.orphan_suppressions.is_empty());
}
