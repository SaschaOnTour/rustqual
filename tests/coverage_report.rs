//! A coverage report names files as the tool that wrote it saw them:
//! `cargo llvm-cov` writes absolute paths, others paths relative to where
//! they ran. Either way they are the files under analysis.

use std::path::Path;
use std::process::Command;

/// `f` runs, but not the line of its branch; `g` never runs.
const LIB: &str = "pub fn f(a: bool) -> u8 {\n    if a {\n        return 1;\n    }\n    2\n}\n\
                   pub fn g() -> u8 {\n    3\n}\n";

/// The report for `LIB` under the path `sf`.
fn lcov(sf: &str) -> String {
    format!(
        "SF:{sf}\nFN:1,_ZN6sample1f17h0123456789abcdefE\nFN:7,_ZN6sample1g17h0123456789abcdefE\n\
         FNDA:1,_ZN6sample1f17h0123456789abcdefE\nFNDA:0,_ZN6sample1g17h0123456789abcdefE\n\
         DA:1,1\nDA:2,0\nDA:3,0\nDA:5,1\nDA:7,0\nDA:8,0\nend_of_record\n"
    )
}

/// The project in `dir/proj`, with its report at `dir/lcov.info`.
fn project(sf: impl Fn(&Path) -> String) -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let proj = dir.path().join("proj");
    std::fs::create_dir_all(proj.join("src")).unwrap();
    std::fs::write(proj.join("src/lib.rs"), LIB).unwrap();
    std::fs::write(proj.join("rustqual.toml"), "").unwrap();
    std::fs::write(dir.path().join("lcov.info"), lcov(&sf(&proj))).unwrap();
    dir
}

/// The coverage findings of a run in `cwd` over `root` with the report of
/// `dir`, as (kind, function), sorted, and what it says on stderr.
fn coverage_findings(dir: &Path, cwd: &Path, root: &str) -> (Vec<(String, String)>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([root, "--no-fail", "--format", "json", "--coverage"])
        .arg(dir.join("lcov.info"))
        .current_dir(cwd)
        .output()
        .expect("rustqual runs");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let warnings = json["tq_warnings"].as_array().cloned().unwrap_or_default();
    let mut found: Vec<(String, String)> = warnings
        .iter()
        .map(|w| {
            (
                w["kind"].as_str().unwrap().into(),
                w["function_name"].as_str().unwrap().into(),
            )
        })
        .filter(|(kind, _): &(String, String)| kind == "uncovered" || kind == "untested_logic")
        .collect();
    found.sort();
    (found, String::from_utf8(output.stderr).unwrap())
}

fn expected() -> Vec<(String, String)> {
    vec![
        ("uncovered".into(), "g".into()),
        ("untested_logic".into(), "f".into()),
    ]
}

#[test]
fn a_report_with_paths_relative_to_the_root_is_read() {
    let dir = project(|_| "src/lib.rs".into());
    let (found, _) = coverage_findings(dir.path(), &dir.path().join("proj"), ".");
    assert_eq!(found, expected());
}

#[test]
fn a_report_with_absolute_paths_is_read() {
    let dir = project(|proj| {
        proj.canonicalize()
            .unwrap()
            .join("src/lib.rs")
            .display()
            .to_string()
    });
    let (found, _) = coverage_findings(dir.path(), &dir.path().join("proj"), ".");
    assert_eq!(found, expected());
}

/// Run from above the project: the report names its files as seen from
/// there, the analysis as seen from the project.
#[test]
fn a_report_with_paths_relative_to_where_it_was_made_is_read() {
    let dir = project(|_| "proj/src/lib.rs".into());
    let (found, _) = coverage_findings(dir.path(), dir.path(), "proj");
    assert_eq!(found, expected());
}

/// A merged report naming the file once relative and once absolute: the
/// two records are one file, and what ran in either ran. Before they were
/// merged, the one kept was the last a hash map gave, run by run.
#[test]
fn a_file_named_twice_in_a_report_adds_up() {
    let dir = project(|_| "src/lib.rs".into());
    let proj = dir.path().join("proj");
    let absolute = proj.canonicalize().unwrap().join("src/lib.rs");
    let idle = "SF:src/lib.rs\nFN:1,_ZN6sample1f17h0123456789abcdefE\n\
                FNDA:0,_ZN6sample1f17h0123456789abcdefE\nDA:1,0\nDA:5,0\nend_of_record\n";
    let report = format!("{idle}{}", lcov(&absolute.display().to_string()));
    std::fs::write(dir.path().join("lcov.info"), report).unwrap();
    for _ in 0..8 {
        let (found, _) = coverage_findings(dir.path(), &proj, ".");
        assert_eq!(found, expected());
    }
}

/// A report about other files says so, and nothing is measured.
#[test]
fn a_report_naming_none_of_the_files_is_reported() {
    let dir = project(|_| "/elsewhere/src/lib.rs".into());
    let (found, stderr) = coverage_findings(dir.path(), &dir.path().join("proj"), ".");
    assert_eq!(found, Vec::<(String, String)>::new());
    assert!(stderr.contains("coverage report"), "{stderr}");
}

/// Run from a directory that holds a file of the same relative name: the
/// report's `src/lib.rs` is that file, not the project's.
#[test]
fn a_relative_path_names_the_file_where_the_report_was_made() {
    let dir = project(|_| "src/lib.rs".into());
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), LIB).unwrap();
    let (found, stderr) = coverage_findings(dir.path(), dir.path(), "proj");
    assert_eq!(found, Vec::<(String, String)>::new());
    assert!(stderr.contains("coverage report"), "{stderr}");
}

/// A run of the free `q` is no run of the method `B::q`: the report keeps
/// them apart by line; on one line lcov cannot, and says nothing of either.
#[test]
fn a_function_is_not_covered_by_a_namesake() {
    let symbol = |path: &str| format!("_ZN6sample{path}17h0123456789abcdefE");
    let (method, free) = (symbol("1B1q"), symbol("1q"));
    let cases = [
        (
            "pub struct B;\nimpl B { pub fn q(&self) -> u8 { 1 } }\npub fn q() -> u8 { 2 }\n",
            (2, 3),
        ),
        (
            "pub struct B; impl B { pub fn q(&self) -> u8 { 1 } } pub fn q() -> u8 { 2 }\n",
            (1, 1),
        ),
    ];
    for (lib, (method_line, free_line)) in cases {
        let apart = method_line != free_line;
        let dir = project(|_| String::new());
        let proj = dir.path().join("proj");
        std::fs::write(proj.join("src/lib.rs"), lib).unwrap();
        let report = format!(
            "SF:src/lib.rs\nFN:{method_line},{method}\nFN:{free_line},{free}\n\
             FNDA:0,{method}\nFNDA:1,{free}\nend_of_record\n"
        );
        std::fs::write(dir.path().join("lcov.info"), report).unwrap();
        let (found, _) = coverage_findings(dir.path(), &proj, ".");
        let uncovered = vec![("uncovered".to_string(), "B::q".to_string())];
        let expected = if apart { uncovered } else { Vec::new() };
        assert_eq!(found, expected, "{lib}");
    }
}
