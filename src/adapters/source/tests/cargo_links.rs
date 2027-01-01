//! Targets reached through links: a target is the file it names, under
//! every name the analysis gives that file; a run over one file belongs to
//! the package it is written in.

use super::cargo_metadata::{targets, workspace, write};
use crate::adapters::source::cargo_metadata::{read, CargoTargets, TargetKind};
use std::os::unix::fs::symlink;
use std::path::Path;

const PACKAGE: &str = "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// The kinds the read gives the file named `name`.
fn kinds_of(read: &CargoTargets, name: &str) -> Vec<TargetKind> {
    let found = targets(read)
        .into_iter()
        .filter(|(_, _, root)| root == name);
    found.map(|(_, kind, _)| kind).collect()
}

/// A run over the one file at `path`, named `t.rs`.
fn alone(path: &Path) -> CargoTargets {
    read(path, Some("t.rs")).expect("cargo answers")
}

/// A workspace of `files`, with a link at `at` to `to`.
fn linked(files: &[(&str, &str)], to: &str, at: &str) -> tempfile::TempDir {
    let dir = workspace();
    write(dir.path(), files);
    let at = dir.path().join(at);
    std::fs::create_dir_all(at.parent().expect("a folder")).unwrap();
    symlink(to, at).unwrap();
    dir
}

/// A manifest of `PACKAGE` with a test target at `path`, and `more`.
fn with_test(path: &str, more: &str) -> String {
    format!("{PACKAGE}[[test]]\nname = \"checks\"\npath = \"{path}\"\n{more}")
}

#[test]
fn a_test_target_that_is_a_link_is_a_test_in_a_run_over_it() {
    let files = [
        ("Cargo.toml", PACKAGE),
        ("src/lib.rs", ""),
        ("real/smoke.rs", ""),
    ];
    let dir = linked(&files, "../real/smoke.rs", "tests/smoke.rs");
    let read = alone(&dir.path().join("tests/smoke.rs"));
    assert_eq!(kinds_of(&read, "t.rs"), [TargetKind::Test]);
}

#[test]
fn a_test_target_in_a_linked_folder_is_one_under_either_name() {
    let manifest = with_test("tests/alias/real.rs", "");
    let dir = linked(
        &[
            ("Cargo.toml", &manifest),
            ("src/lib.rs", ""),
            ("checks/src/real.rs", ""),
        ],
        "../checks/src",
        "tests/alias",
    );
    // The walk does not enter the linked folder: the file is analysed by its
    // real name.
    let whole = read(dir.path(), None).expect("cargo answers");
    assert_eq!(kinds_of(&whole, "checks/src/real.rs"), [TargetKind::Test]);
    assert_eq!(kinds_of(&whole, "tests/alias/real.rs"), [TargetKind::Test]);
    let one = alone(&dir.path().join("tests/alias/real.rs"));
    assert_eq!(kinds_of(&one, "t.rs"), [TargetKind::Test]);
}

#[test]
fn a_target_linked_to_another_package_s_file_keeps_its_package() {
    let lints = "[lints.rust]\ndead_code = \"allow\"\n[workspace]\nmembers = [\"second\"]\n";
    let root = with_test("checks/src/lib.rs", lints);
    let second = PACKAGE.replace("\"p\"", "\"second\"");
    let files = [
        ("Cargo.toml", &*root),
        ("src/lib.rs", ""),
        ("second/Cargo.toml", &second),
        ("second/src/lib.rs", ""),
        ("second/src/x.rs", ""),
    ];
    let dir = linked(&files, "../../second/src/x.rs", "checks/src/lib.rs");
    let read = alone(&dir.path().join("checks/src/lib.rs"));
    assert_eq!(kinds_of(&read, "t.rs"), [TargetKind::Test]);
    let holding: Vec<_> = read
        .packages
        .iter()
        .filter(|p| p.dir.as_deref() == Some(""))
        .collect();
    assert_eq!(holding.len(), 1, "{holding:?}");
    assert_eq!(holding[0].dead_code.as_deref(), Some("allow"));
    let place = Some(("t.rs".to_string(), "checks/src/lib.rs".to_string()));
    assert_eq!(read.alone, place);
}

#[test]
fn a_target_linked_outside_its_package_is_still_its_target() {
    let manifest = with_test("checks/src/lib.rs", "");
    let dir = linked(
        &[
            ("pkg/Cargo.toml", &manifest),
            ("pkg/src/lib.rs", ""),
            ("outside/x.rs", ""),
        ],
        "../../../outside/x.rs",
        "pkg/checks/src/lib.rs",
    );
    let read = alone(&dir.path().join("pkg/checks/src/lib.rs"));
    assert_eq!(kinds_of(&read, "t.rs"), [TargetKind::Test]);
    assert!(read.packages.iter().any(|p| p.dir.as_deref() == Some("")));
}
