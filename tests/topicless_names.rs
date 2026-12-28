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
