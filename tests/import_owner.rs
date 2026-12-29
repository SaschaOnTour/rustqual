//! A glob import inside a function belongs to that function, and every
//! format says which one, even where the import stands on another line.

mod common;

const CODE: &str = "// qual:api\npub fn run() -> u8 {\n    use std::cmp::*;\n    max(1, 2)\n}\n";

/// The output of a run over `CODE` in `format`.
fn output(format: &str) -> String {
    let files = [
        ("src/lib.rs", CODE),
        ("rustqual.toml", "[test_quality]\nenabled = false\n"),
    ];
    common::run_over(&files, &["--no-fail", "--format", format])
}

#[test]
fn every_format_names_the_function_holding_an_import() {
    let json: serde_json::Value = serde_json::from_str(&output("json")).unwrap();
    let warning = &json["wildcard_warnings"][0];
    assert_eq!(warning["function"], "run", "{warning}");
    assert_eq!(warning["function_line"], 2, "{warning}");
    assert_eq!(warning["function_column"], 8, "{warning}");
    assert_eq!(
        (&warning["line"], &warning["column"]),
        (&3.into(), &5.into())
    );
    let html = output("html");
    assert!(html.contains("<td>std::cmp::*</td><td>run</td>"), "{html}");
    let sarif = output("sarif");
    assert!(
        sarif.contains("wildcard import: std::cmp::* in run"),
        "{sarif}"
    );
    let github = output("github");
    assert!(github.contains("in run"), "{github}");
    let text = output("text");
    assert!(text.contains("run — std::cmp::*"), "{text}");
}
