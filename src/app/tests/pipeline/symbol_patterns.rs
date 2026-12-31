//! End to end: an `[[architecture.pattern]]` reports a symbol where its scope
//! forbids it, and nowhere else.

use super::parsed;
use crate::app::pipeline::run_analysis;
use crate::config::Config;

#[test]
fn a_symbol_pattern_reports_only_inside_its_scope() {
    let toml = r#"
        [architecture]
        enabled = true

        [[architecture.pattern]]
        name = "no_unwrap_in_domain"
        forbidden_in = ["src/domain/**"]
        forbid_method_call = ["unwrap"]
        reason = "domain code returns errors"
    "#;
    let mut config: Config = toml::from_str(toml).expect("config");
    config.compile();
    let code = "// qual:api\npub fn f(x: Option<u8>) -> u8 { x.unwrap() }\n";
    let files = parsed(&[("src/domain/a.rs", code), ("src/app/b.rs", code)]);
    let analysis = run_analysis(files, &config);
    let found: Vec<(&str, usize)> = analysis
        .findings
        .architecture
        .iter()
        .filter(|f| f.common.rule_id.contains("no_unwrap_in_domain"))
        .map(|f| (f.common.file.as_str(), f.common.line))
        .collect();
    assert_eq!(
        found,
        [("src/domain/a.rs", 2)],
        "{:?}",
        analysis.findings.architecture
    );
}
