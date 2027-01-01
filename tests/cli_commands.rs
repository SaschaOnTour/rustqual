//! The modes of the command line besides the analysis itself: `--explain`,
//! `--init`, `--completions`, `--save-baseline` / `--compare`, and the
//! `cargo qual` binary. Each is run as a user runs it.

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

/// A field of a protobuf message: its number, then its bytes.
fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![(number << 3) | 2];
    let mut length = bytes.len();
    while length >= 0x80 {
        out.push((length as u8 & 0x7f) | 0x80);
        length >>= 7;
    }
    out.push(length as u8);
    out.extend_from_slice(bytes);
    out
}

/// A SCIP index of `dir` that knows `src/lib.rs`.
fn index_of(dir: &Path) -> Vec<u8> {
    let root = format!("file://{}", dir.canonicalize().unwrap().display());
    let metadata = field(1, &field(3, root.as_bytes()));
    let document = field(2, &field(1, b"src/lib.rs"));
    [metadata, document].concat()
}

#[test]
fn stamp_index_writes_a_stamp_and_refuses_an_outdated_index() {
    let dir = project();
    let none = rustqual(dir.path(), &["--stamp-index"]);
    assert_eq!(none.status.code(), Some(2), "{}", stderr(&none));
    assert!(
        stderr(&none).contains("needs an index"),
        "{}",
        stderr(&none)
    );

    let index = dir.path().join("index.scip");
    std::fs::write(&index, index_of(dir.path())).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&index).unwrap();
    file.set_modified(later).unwrap();
    let stamped = rustqual(dir.path(), &["--scip", "index.scip", "--stamp-index"]);
    assert!(stamped.status.success(), "{}", stderr(&stamped));
    assert!(
        stdout(&stamped).contains("index.scip.stamp"),
        "{}",
        stdout(&stamped)
    );
    assert!(dir.path().join("index.scip.stamp").exists());

    let source = dir.path().join("src/lib.rs");
    std::fs::write(&source, "pub fn g() {}\n").unwrap();
    let much_later = later + std::time::Duration::from_secs(5);
    let file = std::fs::File::options().write(true).open(&source).unwrap();
    file.set_modified(much_later).unwrap();
    let refused = rustqual(dir.path(), &["--scip", "index.scip", "--stamp-index"]);
    assert_eq!(refused.status.code(), Some(2), "{}", stderr(&refused));
    assert!(
        stderr(&refused).contains("src/lib.rs"),
        "{}",
        stderr(&refused)
    );
}

/// Set the time of `path` to `seconds` from now.
fn written_in(path: &Path, seconds: u64) {
    let time = std::time::SystemTime::now() + std::time::Duration::from_secs(seconds);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

#[test]
fn a_stamped_index_is_used_after_a_checkout_writes_the_same_code_again() {
    let dir = project();
    let index = dir.path().join("index.scip");
    std::fs::write(&index, index_of(dir.path())).unwrap();
    written_in(&index, 5);
    let stamped = rustqual(dir.path(), &["--scip", "index.scip", "--stamp-index"]);
    assert!(stamped.status.success(), "{}", stderr(&stamped));
    let source = dir.path().join("src/lib.rs");
    let same = std::fs::read(&source).unwrap();
    std::fs::write(&source, same).unwrap();
    written_in(&source, 10);
    let args = ["--scip", "index.scip", "--fail-on-warnings", "--no-fail"];
    let used = rustqual(dir.path(), &args);
    assert!(!stderr(&used).contains("not used"), "{}", stderr(&used));
}

#[test]
fn an_index_that_is_not_used_gives_no_note_of_crates_it_does_not_know() {
    let dir = project();
    std::fs::create_dir_all(dir.path().join("tools/x/src")).unwrap();
    std::fs::write(dir.path().join("tools/x/src/lib.rs"), "pub fn x() {}\n").unwrap();
    let index = dir.path().join("index.scip");
    std::fs::write(&index, index_of(dir.path())).unwrap();
    written_in(&index, 5);
    let fresh = rustqual(dir.path(), &["--scip", "index.scip", "--no-fail"]);
    assert!(
        stderr(&fresh).contains("does not know"),
        "{}",
        stderr(&fresh)
    );
    written_in(&dir.path().join("src/lib.rs"), 10);
    let outdated = rustqual(dir.path(), &["--scip", "index.scip", "--no-fail"]);
    let said = stderr(&outdated);
    assert!(
        said.contains("not used") && !said.contains("does not know"),
        "{said}"
    );
}

#[test]
fn a_duplicate_marker_is_named_in_every_format() {
    let dir = project();
    std::fs::write(
        dir.path().join("src/lib.rs"),
        "// qual:api\n// qual:api\npub fn f(x: u8) -> u8 {\n    if x > 1 { x } else { 0 }\n}\n",
    )
    .unwrap();
    for format in ["text", "json", "github", "sarif", "html", "ai", "ai-json"] {
        let output = rustqual(dir.path(), &["--format", format, "--no-fail"]);
        let shown = stdout(&output).to_lowercase();
        assert!(shown.contains("duplicate"), "{format}: {shown}");
    }
    let listed = rustqual(dir.path(), &["--findings", "--no-fail"]);
    assert!(stdout(&listed).contains("duplicate"), "{}", stdout(&listed));
}

#[test]
fn stamping_an_index_reads_no_coverage_report() {
    let dir = project();
    let index = dir.path().join("index.scip");
    std::fs::write(&index, index_of(dir.path())).unwrap();
    written_in(&index, 5);
    // A report that would stop an analysis (no JSON export) stops no stamp.
    std::fs::write(dir.path().join("report.txt"), "legacy").unwrap();
    let config = "[test_quality]\ncoverage_file = \"report.txt\"\n";
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    let stamped = rustqual(dir.path(), &["--scip", "index.scip", "--stamp-index"]);
    assert!(stamped.status.success(), "{}", stderr(&stamped));
}
