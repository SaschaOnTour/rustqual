//! What the reports say about a finding: which functions are identical, which
//! merely similar, and which limit a long file was measured against.

use std::path::Path;
use std::process::Command;

fn function(name: &str, last_call: &str) -> String {
    let body: String = (0..8)
        .map(|i| format!("    s.push({i});\n    s.reserve({i});\n"))
        .collect();
    format!("pub fn {name}(s: &mut Vec<u8>) {{\n{body}    s.{last_call}();\n}}\n")
}

fn run(dir: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .arg(".")
        .arg("--no-fail")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("rustqual runs");
    String::from_utf8(output.stdout).expect("utf-8 output")
}

/// Two exact copies (`alpha`, `beta`) and one function that resembles them.
fn twins_and_a_lookalike(args: &[&str]) -> String {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let code = function("alpha", "clear") + &function("beta", "clear") + &function("gamma", "sort");
    std::fs::write(dir.path().join("lib.rs"), code).unwrap();
    run(dir.path(), args)
}

fn json() -> serde_json::Value {
    serde_json::from_str(&twins_and_a_lookalike(&["--format", "json"])).unwrap()
}

fn groups_of_kind(kind: &str) -> Vec<serde_json::Value> {
    let report = json();
    let groups = report["duplicates"].as_array().unwrap();
    groups
        .iter()
        .filter(|g| g["kind"] == kind)
        .cloned()
        .collect()
}

#[test]
fn json_says_which_side_each_function_of_a_near_duplicate_is_on() {
    let near = groups_of_kind("near_duplicate");
    assert_eq!(near.len(), 1);
    let sides: Vec<(String, u64)> = near[0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["name"].as_str().unwrap().to_string(),
                e["side"].as_u64().unwrap(),
            )
        })
        .collect();
    let expected = [("alpha", 1), ("beta", 1), ("gamma", 2)];
    assert_eq!(sides, expected.map(|(n, s)| (n.to_string(), s)));
}

#[test]
fn json_exact_groups_have_no_sides() {
    let exact = groups_of_kind("exact");
    assert_eq!(exact.len(), 1);
    let entries = exact[0]["entries"].as_array().unwrap();
    assert!(entries.iter().all(|e| e.get("side").is_none()));
}

#[test]
fn text_marks_the_two_sides() {
    let text = twins_and_a_lookalike(&["--verbose"]);
    for row in ["[A] alpha", "[A] beta", "[B] gamma"] {
        assert!(text.contains(row), "missing {row} in:\n{text}");
    }
}

#[test]
fn html_marks_the_two_sides() {
    let html = twins_and_a_lookalike(&["--format", "html"]);
    for row in ["[A] alpha", "[A] beta", "[B] gamma"] {
        assert!(html.contains(row), "missing {row}");
    }
}

#[test]
fn ai_does_not_call_a_lookalike_an_exact_copy() {
    let ai = twins_and_a_lookalike(&["--format", "ai-json"]);
    let report: serde_json::Value = serde_json::from_str(&ai).unwrap();
    let details: Vec<&str> = report["findings_by_file"]["lib.rs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["category"] == "duplicate" && f["fn"] == "gamma")
        .map(|f| f["detail"].as_str().unwrap())
        .collect();
    assert_eq!(details.len(), 1, "{ai}");
    assert!(details[0].starts_with("similar ("), "{}", details[0]);
    assert!(!details[0].contains("exact"), "{}", details[0]);
    assert!(!details[0].contains("identical"), "{}", details[0]);
}

#[test]
fn ai_tells_a_twin_which_partner_is_identical_and_which_is_similar() {
    let ai = twins_and_a_lookalike(&["--format", "ai-json"]);
    let report: serde_json::Value = serde_json::from_str(&ai).unwrap();
    let findings = report["findings_by_file"]["lib.rs"].as_array().unwrap();
    let near = findings
        .iter()
        .filter(|f| f["category"] == "duplicate" && f["fn"] == "alpha")
        .filter_map(|f| f["detail"].as_str())
        .find(|d| d.starts_with("similar ("))
        .unwrap_or_else(|| panic!("no near finding for alpha in {ai}"));
    let (similar, identical) = near.split_once("; identical to ").expect(near);
    assert!(
        similar.contains("lib.rs:39") && !similar.contains("lib.rs:20"),
        "{near}"
    );
    assert_eq!(identical, "beta (lib.rs:20:8)");
}

#[test]
fn ai_names_the_limit_a_test_file_was_measured_against() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let constants: String = (0..27).map(|i| format!("const C{i}: u8 = 0;\n")).collect();
    std::fs::write(
        dir.path().join("lib.rs"),
        format!("#![cfg(test)]\n{constants}"),
    )
    .unwrap();
    let config = "[srp]\nfile_length = 300\n[tests]\nfile_length = 5\n";
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    let ai = run(dir.path(), &["--format", "ai-json"]);
    assert!(ai.contains("28 lines (max 5)"), "{ai}");
}

#[test]
fn an_out_of_range_threshold_stops_the_run() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), "fn a() {}\n").unwrap();
    let config = "[duplicates]\nsimilarity_threshold = 85.0\n";
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([".", "--no-fail"])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("[duplicates].similarity_threshold"),
        "{stderr}"
    );
}

#[test]
fn an_allow_does_not_merge_namesakes_from_different_modules() {
    let body = "        let x = compute(1, 2, 3);\n        let y = transform(x, 4);\n        store(y, 5, 6);\n";
    let helper = |module: &str, tail: &str| {
        format!("mod {module} {{\n    pub fn helper(k: u32) -> u32 {{\n{body}        {tail}\n    }}\n}}\n")
    };
    let code = format!(
        "// qual:allow(dry, fragment) reason: \"x\"\npub fn first() {{\n{body}}}\n{}{}",
        helper("a", "k"),
        helper("b", "k + 1"),
    );
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), code).unwrap();
    let config = "[duplicates]\nmin_tokens = 10\n";
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    let report: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    assert_eq!(
        report["summary"]["fragment_groups"], 3,
        "{}",
        report["summary"]
    );
}
