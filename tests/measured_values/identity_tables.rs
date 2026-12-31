//! The tables of a format name the function a finding is about as its list
//! does: three findings on one line are three rows naming three functions.

use super::identity::project;
use super::run;

const PLAIN: &str = "[test_quality]\nenabled = false\n";
const GETTERS: &str = "pub struct S { a: u8, b: u8 }\n// qual:api\n\
                       impl S { pub fn get_a(&self) -> u8 { self.a } pub fn get_b(&self) -> u8 { self.b } \
                       pub fn set_a(&mut self, v: u8) { self.a = v; } }\n\
                       pub struct W(u8);\n// qual:api\n\
                       impl From<u8> for W { fn from(v: u8) -> Self { W(v) } }\n";
const METHODS: [&str; 3] = ["S::get_a", "S::get_b", "S::set_a"];

/// `json`'s `boilerplate[]` names the method of each finding, and none for
/// a finding about a whole `impl`.
#[test]
fn json_boilerplate_names_the_method() {
    let dir = project(GETTERS, PLAIN);
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let mut named: Vec<(u64, String)> = json["boilerplate"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let function = b["function"].as_str().unwrap_or("").to_string();
            (b["line"].as_u64().unwrap(), function)
        })
        .collect();
    named.sort();
    let mut expected: Vec<(u64, String)> = METHODS.iter().map(|m| (3, m.to_string())).collect();
    expected.push((6, String::new()));
    assert_eq!(named, expected, "{json}");
}

/// The rows of the `html` boilerplate table and of the `text` boilerplate
/// list, and the `github` messages, each name every method once.
#[test]
fn every_boilerplate_table_names_the_method() {
    let dir = project(GETTERS, PLAIN);
    let html = run(dir.path(), &["--format", "html"]);
    let text = run(dir.path(), &["--format", "text", "--verbose"]);
    let github = run(dir.path(), &["--format", "github"]);
    for method in METHODS {
        let cell = format!("<td>{method}</td>");
        let row = |l: &&str| l.starts_with("<tr><td>BP-003</td>") && l.contains(&cell);
        assert_eq!(
            html.lines().filter(row).count(),
            1,
            "{method} in html:\n{html}"
        );
        let entry = |l: &&str| l.contains("[BP-003]") && l.contains(method);
        assert_eq!(
            text.lines().filter(entry).count(),
            1,
            "{method} in text:\n{text}"
        );
        let message = |l: &&str| {
            l.starts_with("::warning") && l.contains(method) && l.contains("getter/setter")
        };
        assert_eq!(
            github.lines().filter(message).count(),
            1,
            "{method} in github:\n{github}"
        );
    }
}

const SAME_NAMES: &str = "pub struct A;\n\
    pub trait T { fn f(&self, x: u8) -> u8; }\npub trait U { fn f(&self, x: u8) -> u8; }\n\
    impl T for A { fn f(&self, x: u8) -> u8 { if x > 1 { if x > 2 { 1 } else { 2 } } else { 7 } } } \
    impl U for A { fn f(&self, x: u8) -> u8 { if x > 1 { if x > 2 { 1 } else { 2 } } else { 7 } } }\n\
    impl A { pub fn h(&self) -> u8 { 3 } }\n\
    pub mod a { pub fn g(x: u8, y: u8) -> u8 { let s = x + y; let t = s * 2; let u = t - 1; u } } \
    pub mod b { pub fn g(x: u8, y: u8) -> u8 { let s = x + y; let t = s * 2; let u = t - 1; u } }\n\
    // qual:api\npub fn run() -> u8 { T::f(&A, 1) + U::f(&A, 2) + A.h() }\n\
    #[test] fn x() { assert!(true); }\n";
const SAME_NAMES_CONFIG: &str = "[srp]\nmax_parameters = 1\n[complexity]\nmax_cognitive = 2\n\
    [duplicates]\nmin_lines = 1\nmin_tokens = 1\nmin_statements = 3\n";

/// Each entry of `json` that names a function, as (section, name, line,
/// column): line and column of the function's name, 1-based.
fn named_entries(json: &serde_json::Value) -> Vec<(String, String, u64, u64)> {
    let text = |v: &serde_json::Value, key: &str| v[key].as_str().unwrap_or("").to_string();
    let number = |v: &serde_json::Value, key: &str| v[key].as_u64().unwrap_or(0);
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let mut found = Vec::new();
    let flat = [
        ("tq_warnings", "function_name"),
        ("dead_code", "qualified_name"),
        ("structural_warnings", "name"),
    ];
    for (section, key) in flat {
        for e in list(&json[section]) {
            found.push((
                section.into(),
                text(&e, key),
                number(&e, "line"),
                number(&e, "column"),
            ));
        }
    }
    for e in list(&json["srp"]["param_warnings"]) {
        let at = (number(&e, "line"), number(&e, "column"));
        found.push((
            "param_warnings".into(),
            text(&e, "function_name"),
            at.0,
            at.1,
        ));
    }
    for g in list(&json["duplicates"]) {
        for e in list(&g["entries"]) {
            let at = (number(&e, "line"), number(&e, "column"));
            found.push(("duplicates".into(), text(&e, "qualified_name"), at.0, at.1));
        }
    }
    for e in list(&json["complexity_findings"]) {
        let at = (number(&e, "function_line"), number(&e, "function_column"));
        found.push((
            "complexity_findings".into(),
            text(&e, "function"),
            at.0,
            at.1,
        ));
    }
    for g in list(&json["fragments"]) {
        for e in list(&g["entries"]) {
            let at = (number(&e, "function_line"), number(&e, "function_column"));
            found.push(("fragments".into(), text(&e, "qualified_name"), at.0, at.1));
        }
    }
    found
}

/// Two methods named `A::f` on one line, and two functions in modules: each
/// entry naming a function says where its name stands, and that is the place
/// of the function `functions[]` lists under that name.
#[test]
fn every_json_entry_naming_a_function_says_where_it_stands() {
    let dir = project(SAME_NAMES, SAME_NAMES_CONFIG);
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let functions: Vec<(String, u64, u64)> = json["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let name = f["qualified_name"].as_str().unwrap().to_string();
            (
                name,
                f["line"].as_u64().unwrap(),
                f["column"].as_u64().unwrap(),
            )
        })
        .collect();
    let entries = named_entries(&json);
    for section in [
        "tq_warnings",
        "dead_code",
        "structural_warnings",
        "param_warnings",
    ] {
        assert!(
            entries.iter().any(|e| e.0 == section),
            "{section} in {json}"
        );
    }
    for section in ["duplicates", "fragments"] {
        assert!(
            entries.iter().any(|e| e.0 == section),
            "{section} in {json}"
        );
    }
    for (section, name, line, column) in &entries {
        let place = (name.clone(), *line, *column);
        assert!(
            functions.contains(&place),
            "{section}: {place:?} not in {functions:?}"
        );
    }
    let mut twins: Vec<u64> = entries
        .iter()
        .filter(|e| e.0 == "complexity_findings" && e.1 == "A::f")
        .map(|e| e.3)
        .collect();
    twins.sort_unstable();
    twins.dedup();
    assert_eq!(twins.len(), 2, "the two `A::f` stay apart: {entries:?}");
}

/// SARIF counts columns in Unicode code points, as rustqual does, and says
/// so; a finding about a function starts at its name.
#[test]
fn sarif_puts_a_function_finding_at_its_name() {
    let dir = project(SAME_NAMES, SAME_NAMES_CONFIG);
    let sarif: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "sarif"])).unwrap();
    let run0 = &sarif["runs"][0];
    assert_eq!(run0["columnKind"], "unicodeCodePoints", "{sarif}");
    let mut columns: Vec<u64> = run0["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| {
            r["ruleId"] == "CX-001" && r["message"]["text"].as_str().unwrap().contains("A::f")
        })
        .map(|r| {
            r["locations"][0]["physicalLocation"]["region"]["startColumn"]
                .as_u64()
                .unwrap_or(0)
        })
        .collect();
    columns.sort_unstable();
    let line = SAME_NAMES.lines().nth(3).unwrap();
    let names: Vec<u64> = line
        .match_indices("fn f")
        .map(|(i, _)| i as u64 + 4)
        .collect();
    assert_eq!(columns, names, "{sarif}");
}

/// `json`'s `boilerplate[]` and `dead_types[]` say the column of what they
/// are about, as every other format does: findings on one line are told
/// apart by place, not by name.
#[test]
fn json_boilerplate_and_dead_types_carry_their_column() {
    let code = format!("{GETTERS}struct Unused; struct Spare;\n");
    let dir = project(&code, PLAIN);
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let places = |section: &str| -> Vec<(u64, Option<u64>)> {
        let entries = json[section].as_array().unwrap().iter();
        let mut places: Vec<(u64, Option<u64>)> = entries
            .map(|b| (b["line"].as_u64().unwrap(), b["column"].as_u64()))
            .collect();
        places.sort();
        places
    };
    let getters: Vec<(u64, Option<u64>)> = places("boilerplate")
        .into_iter()
        .filter(|p| p.0 == 3)
        .collect();
    assert_eq!(
        getters,
        [(3, Some(17)), (3, Some(54)), (3, Some(91))],
        "{json}"
    );
    let spares: Vec<(u64, Option<u64>)> = places("dead_types")
        .into_iter()
        .filter(|p| p.0 == 7)
        .collect();
    assert_eq!(spares, [(7, Some(8)), (7, Some(23))], "{json}");
}
