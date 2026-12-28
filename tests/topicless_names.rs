//! A module name without a topic (SRP-004) is reported in every format that
//! reports findings; `dot` draws the call graph only.

use std::process::Command;

/// Each format, how to ask for it, and what it says about `src/utils.rs`.
const FORMATS: [(&str, &[&str], &str); 8] = [
    ("text", &[], "SRP_NAME"),
    ("verbose", &["--verbose"], "says nothing about its content"),
    ("findings", &["--findings"], "SRP_NAME"),
    ("json", &["--format", "json"], "\"name_warnings\""),
    ("ai", &["--format", "ai"], "srp_name"),
    ("ai-json", &["--format", "ai-json"], "\"srp_name\""),
    ("sarif", &["--format", "sarif"], "\"SRP-004\""),
    (
        "html",
        &["--format", "html"],
        "says nothing about its content",
    ),
];

#[test]
fn every_format_reports_a_module_name_without_a_topic() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "pub mod utils;\n").unwrap();
    std::fs::write(
        dir.path().join("src/utils.rs"),
        "// qual:api\npub fn f() {}\n",
    )
    .unwrap();
    for (format, args, says) in FORMATS.iter().chain([&(
        "github",
        &["--format", "github"][..],
        "says nothing about its content",
    )]) {
        let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
            .args(["."])
            .args(*args)
            .current_dir(dir.path())
            .output()
            .expect("rustqual runs");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains(says), "{format} does not report it:\n{text}");
        assert!(text.contains("utils"), "{format} does not name it:\n{text}");
        assert_eq!(output.status.code(), Some(1), "a finding fails the run");
    }
}

/// The finding is about the file, so it names no function, not even one in
/// line 1 where the finding is reported; nor does a too-long file.
#[test]
fn a_file_finding_names_no_function() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let files = [
        ("src/lib.rs", "pub mod utils;\n"),
        ("src/utils.rs", "pub fn first() {}\npub fn second() {}\n"),
        ("rustqual.toml", "[srp]\nfile_length = 1\n"),
    ];
    for (path, text) in files {
        std::fs::write(dir.path().join(path), text).unwrap();
    }
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
            .arg(".")
            .args(args)
            .current_dir(dir.path())
            .output()
            .expect("rustqual runs");
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    let text = run(&["--findings"]);
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("SRP_NAME") || l.contains("SRP_MODULE"))
        .collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines.iter().all(|l| !l.contains(" in ")), "{text}");
    let json: serde_json::Value = serde_json::from_str(&run(&["--format", "ai-json"])).unwrap();
    let entries = json["findings_by_file"]["src/utils.rs"].as_array().unwrap();
    let srp: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|e| {
            e["category"]
                .as_str()
                .is_some_and(|c| c.starts_with("srp_"))
        })
        .collect();
    assert_eq!(srp.len(), 2, "{json}");
    assert!(srp.iter().all(|e| e["fn"] == ""), "{json}");
}

/// With few findings the summary puts each one's place under its dimension.
#[test]
fn the_summary_shows_where_the_name_is() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "pub mod utils;\n").unwrap();
    std::fs::write(
        dir.path().join("src/utils.rs"),
        "// qual:api\npub fn f() {}\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .arg(".")
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let text = String::from_utf8_lossy(&output.stdout);
    let srp = text
        .lines()
        .position(|l| l.trim_start().starts_with("SRP:"));
    let next = srp.and_then(|i| text.lines().nth(i + 1)).unwrap_or("");
    assert!(next.contains("src/utils.rs:1"), "{text}");
}
