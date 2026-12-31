//! How a coverage report gets to the analysis: read once, from a pipe as
//! from a file, and believed only for what it measured of the code as it is.

mod json_export;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use json_export::{entry, export};

/// `f` runs, `g` never does.
const LIB: &str = "pub fn f() -> u8 {\n    1\n}\npub fn g() -> u8 {\n    2\n}\n";

/// The report for `LIB` at `file`.
fn report(file: &str) -> String {
    let functions = [("f", 1, 1, 1), ("g", 4, 1, 0)];
    let lines = [(1, 1), (2, 1), (4, 0), (5, 0)];
    export(&[entry(file, &functions, &lines)])
}

/// A project of `LIB` with `toml` as its configuration.
fn project(toml: &str) -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), LIB).unwrap();
    std::fs::write(dir.path().join("rustqual.toml"), toml).unwrap();
    dir
}

/// What a run over `dir` with `--coverage report` finds, handed `input` on
/// stdin: the coverage findings as (kind, function), what the summary says
/// of the coverage, and stderr.
fn run(dir: &Path, report: &str, input: &str) -> (Vec<(String, String)>, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([".", "--no-fail", "--format", "json", "--coverage", report])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rustqual runs");
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let warnings = json["tq_warnings"].as_array().cloned().unwrap_or_default();
    let field = |w: &serde_json::Value, k: &str| w[k].as_str().unwrap_or_default().to_string();
    let mut found: Vec<(String, String)> = warnings
        .iter()
        .map(|w| (field(w, "kind"), field(w, "function_name")))
        .filter(|(kind, _)| kind == "uncovered")
        .collect();
    found.sort();
    let mode = field(&json["summary"], "coverage");
    (found, mode, String::from_utf8(output.stderr).unwrap())
}

fn never_ran() -> Vec<(String, String)> {
    vec![("uncovered".into(), "g".into())]
}

/// A report that arrives through a pipe is read once: the check that it is
/// a JSON export does not use it up before the analysis.
#[test]
fn a_report_through_a_pipe_is_measured() {
    let dir = project("[duplicates]\nenabled = false\n");
    let (found, mode, stderr) = run(dir.path(), "/dev/stdin", &report("src/lib.rs"));
    assert_eq!(found, never_ran(), "{stderr}");
    assert_eq!(mode, "measured", "{stderr}");
}

/// A report that measures none of the analysed functions is no
/// measurement: the summary does not say so, and a warning says why, for a
/// report of other files as for one that cannot be read.
#[test]
fn a_report_that_measures_nothing_says_why() {
    let cases = [
        (
            report("other/lib.rs"),
            "measures none of the analysed functions",
        ),
        (
            "{\"data\": [".to_string(),
            "is no coverage report (the JSON export does not parse",
        ),
    ];
    for (text, why) in cases {
        let dir = project("[duplicates]\nenabled = false\n");
        std::fs::write(dir.path().join("coverage.json"), text).unwrap();
        let (found, mode, stderr) = run(dir.path(), "coverage.json", "");
        assert_eq!(found, Vec::<(String, String)>::new());
        assert_ne!(mode, "measured");
        assert!(stderr.contains(why), "{stderr}");
    }
}

/// Without the TQ pass no report is read, and nothing is measured.
#[test]
fn without_test_quality_nothing_is_measured() {
    let dir = project("[duplicates]\nenabled = false\n[test_quality]\nenabled = false\n");
    std::fs::write(dir.path().join("coverage.json"), report("src/lib.rs")).unwrap();
    let (_, mode, stderr) = run(dir.path(), "coverage.json", "");
    assert_ne!(mode, "measured", "{stderr}");
}

/// A file written after the report has lines the report does not know: its
/// data is left out, so no zero of moved code is a finding, and a warning
/// says which file and what to do.
#[test]
fn a_file_changed_after_the_report_is_left_out() {
    let dir = project("[duplicates]\nenabled = false\n");
    let path = dir.path().join("coverage.json");
    std::fs::write(&path, report("src/lib.rs")).unwrap();
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(earlier).unwrap();
    let (found, mode, stderr) = run(dir.path(), "coverage.json", "");
    assert_eq!(found, Vec::<(String, String)>::new());
    assert_ne!(mode, "measured");
    assert!(
        stderr.contains("src/lib.rs changed after the coverage report"),
        "{stderr}"
    );
}

/// A marker for a coverage finding is judged only where its function was
/// measured: left out of a report that is older than the file, or without a
/// report, it is no stale marker, since nothing could have found the finding.
#[test]
fn a_coverage_marker_without_a_measurement_is_not_stale() {
    let marked = LIB.replace(
        "pub fn g()",
        "// qual:allow(test_quality, uncovered) reason: \"tested elsewhere\"\npub fn g()",
    );
    let dir = project("[duplicates]\nenabled = false\n");
    std::fs::write(dir.path().join("src/lib.rs"), &marked).unwrap();
    let functions = [("f", 1, 1, 1), ("g", 5, 1, 0)];
    let lines = [(1, 1), (2, 1), (5, 0), (6, 0)];
    let path = dir.path().join("coverage.json");
    std::fs::write(&path, export(&[entry("src/lib.rs", &functions, &lines)])).unwrap();
    let orphans = |report: &str| {
        let (_, _, stderr) = run(dir.path(), report, "");
        let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
            .args([".", "--no-fail", "--findings", "--coverage", report])
            .current_dir(dir.path())
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        (text.contains("ORPHAN_SUPPRESSION"), stderr)
    };
    assert!(!orphans("coverage.json").0, "measured, the marker works");
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(earlier).unwrap();
    let (stale, stderr) = orphans("coverage.json");
    assert!(stderr.contains("changed after"), "{stderr}");
    assert!(!stale, "left out of the report: not judged");
    assert!(!orphans("missing.json").0, "no report: not judged");
}

/// A run over one file judges that file's time too: the root is the file.
#[test]
fn a_single_file_changed_after_the_report_is_left_out() {
    let dir = project("");
    let path = dir.path().join("coverage.json");
    std::fs::write(&path, report("src/lib.rs")).unwrap();
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(earlier).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([
            "src/lib.rs",
            "--no-fail",
            "--findings",
            "--coverage",
            "coverage.json",
        ])
        .current_dir(dir.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("src/lib.rs changed after"), "{stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("TQ_UNCOVERED"), "{stdout}");
}

/// Files changed after the report are named in their order, whatever order
/// the report or the file system gives them.
#[test]
fn changed_files_are_named_in_order() {
    let dir = project("[duplicates]\nenabled = false\n");
    let lib = "pub mod b;\npub mod a;\n";
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(dir.path().join("src/a.rs"), LIB).unwrap();
    std::fs::write(dir.path().join("src/b.rs"), LIB).unwrap();
    let functions = [("f", 1, 1, 1), ("g", 4, 1, 0)];
    let lines = [(1, 1), (4, 0)];
    let entries = [
        entry("src/b.rs", &functions, &lines),
        entry("src/a.rs", &functions, &lines),
    ];
    let path = dir.path().join("coverage.json");
    std::fs::write(&path, export(&entries)).unwrap();
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(earlier).unwrap();
    let (_, _, stderr) = run(dir.path(), "coverage.json", "");
    assert!(
        stderr.contains("src/a.rs, src/b.rs changed after"),
        "{stderr}"
    );
}
