//! A test module means the same whether its body stands inline or in a file of
//! its own.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::OrphanSuppression;

/// The markers reported for `lib`, declaring a test module `t`, and its `body`.
fn reported(lib: &str, body: &str, inline: bool) -> Vec<String> {
    let parse = |path: &str, code: String| {
        let syntax = syn::parse_file(&code).unwrap();
        (path.to_string(), code, syntax)
    };
    let parsed = if inline {
        let module = format!("{lib}\n#[cfg(test)] mod t {{\n{body}\n}}");
        vec![parse("src/lib.rs", module)]
    } else {
        let declared = format!("{lib}\n#[cfg(test)] mod t;");
        vec![
            parse("src/lib.rs", declared),
            parse("src/t.rs", body.to_string()),
        ]
    };
    let analysis = run_analysis(parsed, &Config::default());
    let what = |o: &OrphanSuppression| o.reason.clone().unwrap_or_default();
    let orphans = &analysis.findings.orphan_suppressions;
    orphans.iter().map(what).collect()
}

#[test]
fn a_marker_in_a_test_module_is_reported_wherever_the_module_lives() {
    let lib = "fn work() {}\nfn run() { work(); }";
    for marker in ["qual:test_helper", "qual:api"] {
        let body = format!(
            "// {marker}\npub fn aux() {{ super::run(); }}\n#[test] fn unit() {{ aux(); assert!(true); }}"
        );
        let inline = reported(lib, &body, true);
        assert_eq!(inline.len(), 1, "{marker}: {inline:?}");
        assert!(inline[0].contains("a marker excuses nothing"), "{inline:?}");
        assert_eq!(reported(lib, &body, false), inline, "{marker}");
    }
}

#[test]
fn a_marker_on_a_production_helper_stays_silent() {
    let lib = "// qual:test_helper\npub fn aux() {}";
    let body = "#[test] fn unit() { super::aux(); assert!(true); }";
    for inline in [true, false] {
        assert_eq!(reported(lib, body, inline), Vec::<String>::new());
    }
}

#[test]
fn a_qual_api_in_test_code_excuses_no_dead_code() {
    // Test code is no API: the marker excuses nothing there and says so, and
    // what nothing uses is reported all the same.
    let code = "// qual:api\npub fn run() {}\n#[cfg(test)] mod t {\n\
                // qual:api\nfn unused() {}\n\
                // qual:api\nstruct Unused;\n\
                // qual:api\nstruct Fill { pub x: u8 }\n\
                #[test] fn unit() { super::run(); let _ = Fill { x: 1 }; }\n}";
    let parsed = vec![(
        "src/lib.rs".to_string(),
        code.to_string(),
        syn::parse_file(code).unwrap(),
    )];
    let analysis = run_analysis(parsed, &Config::default());
    let summary = &analysis.summary;
    let counts = (
        summary.dead_code_warnings,
        summary.dead_type_warnings,
        summary.unread_field_warnings,
    );
    assert_eq!(counts, (1, 1, 1), "dead fn, dead type, unread field");
    let orphans = &analysis.findings.orphan_suppressions;
    let exempt = |o: &&OrphanSuppression| {
        let reason = o.reason.as_deref().unwrap_or("");
        reason.contains("it is test code, where a marker excuses nothing")
    };
    assert_eq!(orphans.iter().filter(exempt).count(), 3, "{orphans:?}");
}

#[test]
fn a_qual_api_on_a_function_named_with_an_underscore_is_judged_by_its_use() {
    // A leading `_` excuses dead code only, not the untested check, so the
    // marker is not "exempt anyway": production calls it, so it is spent.
    let code = "// qual:api\npub fn _run() {}\npub fn caller() { _run(); }";
    let parsed = vec![(
        "src/lib.rs".to_string(),
        code.to_string(),
        syn::parse_file(code).unwrap(),
    )];
    let analysis = run_analysis(parsed, &Config::default());
    let reasons: Vec<String> = analysis
        .findings
        .orphan_suppressions
        .iter()
        .map(|o| o.reason.clone().unwrap_or_default())
        .collect();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(reasons[0].contains("production uses _run"), "{reasons:?}");
}
