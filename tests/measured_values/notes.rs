//! The nearly-full note: in the formats without values too, and never a
//! reason for a run to fail.

use std::process::Command;

use super::{project, run};

/// The note reaches the formats that show no values too: `github` as a
/// notice, the plain text among its notes. `--findings` lists findings only.
#[test]
fn the_nearly_full_note_reaches_the_other_formats() {
    let dir = project();
    let noted = |output: &str, path: &str| {
        output
            .lines()
            .any(|line| line.contains(path) && line.contains("nearly full"))
    };
    for (format, args) in [("github", &["--format", "github"][..]), ("text", &[][..])] {
        let output = run(dir.path(), args);
        assert!(noted(&output, "src/lib.rs"), "{format}:\n{output}");
        assert!(!noted(&output, "src/roomy.rs"), "{format}:\n{output}");
    }
    let github = run(dir.path(), &["--format", "github"]);
    assert!(github.contains("::notice file=src/lib.rs"), "{github}");
    let findings = run(dir.path(), &["--findings"]);
    assert!(!findings.contains("nearly full"), "{findings}");
}

#[test]
fn a_nearly_full_file_does_not_fail_a_run() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "[srp]\nnearly_full = 0.001\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([".", "--fail-on-warnings"])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("nearly full"), "{text}");
    assert!(output.status.success(), "{output:?}");
}
