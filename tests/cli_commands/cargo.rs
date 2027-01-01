//! The modes that ask Cargo: `--stamp-index` and `--cargo-metadata`.

use super::{project, rustqual, stderr, stdout};
use std::path::Path;
use std::process::Output;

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

/// A manifest and a lock file of a package `probe` at `dir`: a stamp needs
/// cargo to describe what the index was built from.
fn package(dir: &Path) {
    let manifest = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    let lock = "version = 4\n\n[[package]]\nname = \"probe\"\nversion = \"0.1.0\"\n";
    std::fs::write(dir.join("Cargo.lock"), lock).unwrap();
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
    package(dir.path());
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
    package(dir.path());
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
    package(dir.path());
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

/// What the JSON summary says about where the crate targets came from.
fn crate_targets(output: &Output) -> String {
    let json: serde_json::Value = serde_json::from_str(&stdout(output)).expect("json");
    json["summary"]["crate_targets"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[test]
fn cargo_metadata_decides_the_targets_as_the_mode_says() {
    let dir = project();
    package(dir.path());
    let json = ["--format", "json", "--no-fail"];
    let with = |mode: &str| {
        rustqual(
            dir.path(),
            &[&json[..], &["--cargo-metadata", mode]].concat(),
        )
    };
    assert_eq!(crate_targets(&with("auto")), "cargo");
    assert_eq!(crate_targets(&with("required")), "cargo");
    assert_eq!(crate_targets(&with("off")), "paths");
    // A manifest cargo rejects: `auto` guesses and says so, `required` stops.
    std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \n").unwrap();
    let auto = with("auto");
    assert_eq!(crate_targets(&auto), "paths");
    assert!(
        stderr(&auto).contains("guessed from paths"),
        "{}",
        stderr(&auto)
    );
    let required = with("required");
    assert!(!required.status.success());
    assert!(
        stderr(&required).contains("cargo metadata failed"),
        "{}",
        stderr(&required)
    );
}
