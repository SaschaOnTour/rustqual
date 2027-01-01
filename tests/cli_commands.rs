//! The modes of the command line besides the analysis itself: `--explain`,
//! `--init`, `--completions`, `--save-baseline` / `--compare`, and the
//! `cargo qual` binary. Each is run as a user runs it.

#[path = "cli_commands/cargo.rs"]
mod cargo;

use std::path::Path;
use std::process::{Command, Output};

/// A project with one function that has logic, so the analysis has findings.
fn project() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "// qual:api\npub fn f(x: u8) -> u8 {\n    if x > 1 { x } else { 0 }\n}\n",
    )
    .unwrap();
    dir
}

/// `rustqual` with `args`, run in `dir`.
fn rustqual(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("rustqual runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn explain_answers_for_a_rule_the_markers_and_a_file() {
    let dir = project();
    let allow = rustqual(dir.path(), &["--explain", "allow"]);
    assert!(allow.status.success());
    assert!(stdout(&allow).contains("qual:allow"), "{}", stdout(&allow));

    let card = rustqual(dir.path(), &["--explain", "bp-009"]);
    assert!(card.status.success());
    assert!(stdout(&card).contains("BP-009"), "{}", stdout(&card));

    let file = rustqual(dir.path(), &["--explain", "src/lib.rs"]);
    assert!(file.status.success(), "{}", stderr(&file));
    assert!(stdout(&file).contains("src/lib.rs"), "{}", stdout(&file));
}

#[test]
fn explain_of_what_is_neither_names_the_modes() {
    let dir = project();
    let missing = rustqual(dir.path(), &["--explain", "nothing.rs"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("--explain modes"),
        "{}",
        stderr(&missing)
    );

    std::fs::write(dir.path().join("broken.rs"), "fn (").unwrap();
    let broken = rustqual(dir.path(), &["--explain", "broken.rs"]);
    assert_eq!(broken.status.code(), Some(1));
    assert!(
        stderr(&broken).contains("Error parsing"),
        "{}",
        stderr(&broken)
    );
}

#[test]
fn init_writes_a_config_once() {
    let dir = project();
    let first = rustqual(dir.path(), &["--init"]);
    assert!(first.status.success(), "{}", stderr(&first));
    let written = std::fs::read_to_string(dir.path().join("rustqual.toml")).unwrap();
    assert!(written.contains("[complexity]"), "{written}");

    let again = rustqual(dir.path(), &["--init"]);
    assert_eq!(again.status.code(), Some(1));
    assert!(
        stderr(&again).contains("already exists"),
        "{}",
        stderr(&again)
    );
}

#[test]
fn init_without_rust_files_writes_the_defaults() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let output = rustqual(dir.path(), &["--init"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(dir.path().join("rustqual.toml").exists());
}

#[test]
fn completions_are_written_for_a_shell() {
    let dir = project();
    let output = rustqual(dir.path(), &["--completions", "bash"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("rustqual"), "{}", stdout(&output));
}

#[test]
fn a_baseline_is_saved_and_compared_against() {
    let dir = project();
    let saved = rustqual(
        dir.path(),
        &[".", "--no-fail", "--save-baseline", "base.json"],
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    assert!(
        stderr(&saved).contains("Baseline saved"),
        "{}",
        stderr(&saved)
    );
    assert!(dir.path().join("base.json").exists());

    let compared = rustqual(
        dir.path(),
        &[
            ".",
            "--no-fail",
            "--compare",
            "base.json",
            "--fail-on-regression",
        ],
    );
    assert!(compared.status.success(), "{}", stderr(&compared));

    let missing = rustqual(dir.path(), &[".", "--no-fail", "--compare", "none.json"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("Error reading baseline"),
        "{}",
        stderr(&missing)
    );
}

#[test]
fn a_regression_against_the_baseline_fails_when_asked() {
    let dir = project();
    let saved = rustqual(
        dir.path(),
        &[".", "--no-fail", "--save-baseline", "base.json"],
    );
    assert!(saved.status.success(), "{}", stderr(&saved));
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "// qual:api\npub fn f(x: u8) -> u8 {\n    if x > 1 { if x > 2 { if x > 3 { x } else { 1 } } else { 2 } } else { 0 }\n}\n",
    )
    .unwrap();
    let compared = rustqual(
        dir.path(),
        &[
            ".",
            "--no-fail",
            "--compare",
            "base.json",
            "--fail-on-regression",
        ],
    );
    assert_eq!(compared.status.code(), Some(1), "{}", stdout(&compared));
}

/// `cargo qual …` runs this binary with `qual` as its first argument.
#[test]
fn cargo_qual_runs_the_analysis_and_reports_its_exit_code() {
    let dir = project();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cargo-qual"))
            .args(args)
            .current_dir(dir.path())
            .output()
            .expect("cargo-qual runs")
    };
    assert!(run(&["qual", ".", "--no-fail"]).status.success());
    let unused = "fn unused(x: u8) -> bool {\n    x > 42\n}\n";
    std::fs::write(dir.path().join("src/lib.rs"), unused).unwrap();
    assert_eq!(run(&["qual", "."]).status.code(), Some(1));
}
