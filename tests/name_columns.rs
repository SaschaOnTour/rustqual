//! A name at the start of its line stands in column 1: a column like any
//! other, shown in json and sarif as the others are.

mod common;

/// The output of a run over `code` in `format`, parsed.
fn output(code: &str, format: &str) -> serde_json::Value {
    let config = "[test_quality]\nenabled = false\n[srp]\nmax_parameters = 1\n";
    let files = [("src/lib.rs", code), ("rustqual.toml", config)];
    let out = common::run_over(&files, &["--no-fail", "--format", format]);
    serde_json::from_str(&out).unwrap()
}

#[test]
fn a_name_in_the_first_column_has_column_one() {
    let code = "pub fn\nf(x: u8, y: u8) {}\n";
    let json = output(code, "json");
    let dead = &json["dead_code"][0];
    assert_eq!(dead["column"], 1, "{dead}");
    let params = &json["srp"]["param_warnings"][0];
    assert_eq!(params["column"], 1, "{json}");
    let sarif = output(code, "sarif");
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    for result in results {
        let region = &result["locations"][0]["physicalLocation"]["region"];
        assert_eq!(region["startColumn"], 1, "{result}");
    }
    assert_eq!(results.len(), 2, "{sarif}");
}

/// Two functions of one name on one line, each with too many parameters.
const TWINS: &str = "pub mod m { pub struct A; impl A { pub fn f(x: u8, y: u8) {} } } \
                     pub mod n { pub struct A; impl A { pub fn f(x: u8, y: u8) {} } }\n";

#[test]
fn namesakes_on_one_line_stay_two_in_every_list() {
    let ai = output(TWINS, "ai-json");
    let entries = ai["findings_by_file"]["src/lib.rs"].as_array().unwrap();
    let mut columns: Vec<u64> = entries
        .iter()
        .filter(|e| e["category"] == "srp_params")
        .map(|e| e["column"].as_u64().unwrap())
        .collect();
    columns.sort();
    assert_eq!(columns, [43, 108], "{ai}");
    let mut types: Vec<u64> = entries
        .iter()
        .filter(|e| e["category"] == "dead_type")
        .map(|e| e["column"].as_u64().unwrap())
        .collect();
    types.sort();
    assert_eq!(types, [24, 89], "{ai}");
}

#[test]
fn github_and_findings_name_the_column_of_each_namesake() {
    let config = "[test_quality]\nenabled = false\n[srp]\nmax_parameters = 1\n";
    let files = [("src/lib.rs", TWINS), ("rustqual.toml", config)];
    let gh = common::run_over(&files, &["--no-fail", "--format", "github"]);
    assert!(gh.contains("file=src/lib.rs,line=1,col=43::"), "{gh}");
    assert!(gh.contains("file=src/lib.rs,line=1,col=108::"), "{gh}");
    let list = common::run_over(&files, &["--no-fail", "--findings"]);
    assert!(
        list.contains("src/lib.rs:1:43  ") && list.contains("src/lib.rs:1:108  "),
        "{list}"
    );
}
