//! `cargo metadata` read for a workspace written to disk: cargo itself
//! decides the targets, the reader names them as the analysis names files.

use std::fs;
use std::path::Path;

use crate::adapters::source::cargo_metadata::{read, CargoTargets, TargetKind, NO_MANIFEST};

pub(super) fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

pub(super) fn workspace() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("test_").tempdir().unwrap()
}

/// Each (package dir, kind, root) the read gives, sorted.
pub(super) fn targets(read: &CargoTargets) -> Vec<(String, TargetKind, String)> {
    let mut found: Vec<_> = read
        .packages
        .iter()
        .flat_map(|p| {
            p.targets
                .iter()
                .map(|t| (p.dir.clone().unwrap_or_default(), t.kind, t.root.clone()))
        })
        .collect();
    found.sort_by(|a, b| (&a.0, &a.2).cmp(&(&b.0, &b.2)));
    found
}

const PACKAGE: &str = r#"[package]
name = "probe-pkg"
version = "0.1.0"
edition = "2021"
autotests = false

[lib]
path = "lib/mod.rs"

[[test]]
name = "smoke"
path = "checks/smoke.rs"
"#;

#[test]
fn the_targets_are_what_cargo_builds() {
    let dir = workspace();
    write(
        dir.path(),
        &[
            ("Cargo.toml", PACKAGE),
            ("lib/mod.rs", ""),
            ("checks/smoke.rs", ""),
            ("tests/input.rs", ""),
            ("src/bin/tool.rs", "fn main() {}"),
        ],
    );
    let read = read(dir.path(), None).expect("cargo answers");
    let found = targets(&read);
    let kinds: Vec<(TargetKind, &str)> = found.iter().map(|(_, k, r)| (*k, r.as_str())).collect();
    assert_eq!(
        kinds,
        [
            (TargetKind::Test, "checks/smoke.rs"),
            (TargetKind::Lib, "lib/mod.rs"),
            (TargetKind::Bin, "src/bin/tool.rs"),
        ],
        "`tests/input.rs` is no target with `autotests = false`"
    );
    assert_eq!(read.packages[0].dir.as_deref(), Some(""));
    let lib = read.packages[0]
        .targets
        .iter()
        .find(|t| t.kind == TargetKind::Lib);
    assert_eq!(lib.map(|t| t.name.as_str()), Some("probe_pkg"));
}

#[test]
fn an_analysis_of_a_member_names_its_files_from_there() {
    let dir = workspace();
    let member = "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    write(
        dir.path(),
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\"]\nresolver = \"2\"\n",
            ),
            ("crates/a/Cargo.toml", member),
            ("crates/a/src/lib.rs", ""),
            ("crates/b/Cargo.toml", &member.replace("member", "other")),
            ("crates/b/src/lib.rs", ""),
        ],
    );
    let read = read(&dir.path().join("crates/a"), None).expect("cargo answers");
    assert_eq!(
        targets(&read),
        [(String::new(), TargetKind::Lib, "src/lib.rs".to_string())],
        "what lies outside the analysed directory is left out"
    );
}

#[test]
fn a_lint_level_is_read_from_the_package_or_the_workspace() {
    let dir = workspace();
    let own = "[package]\nname = \"own\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lints.rust]\ndead_code = \"allow\"\n";
    let inherits = "[package]\nname = \"inherits\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lints]\nworkspace = true\n";
    let root = "[workspace]\nmembers = [\"own\", \"inherits\"]\nresolver = \"2\"\n\n[workspace.lints.rust]\nunused = { level = \"forbid\", priority = -1 }\n";
    write(
        dir.path(),
        &[
            ("Cargo.toml", root),
            ("own/Cargo.toml", own),
            ("own/src/lib.rs", ""),
            ("inherits/Cargo.toml", inherits),
            ("inherits/src/lib.rs", ""),
        ],
    );
    let read = read(dir.path(), None).expect("cargo answers");
    let mut levels: Vec<_> = read
        .packages
        .iter()
        .map(|p| (p.dir.as_deref().unwrap_or_default(), p.dead_code.as_deref()))
        .collect();
    levels.sort();
    assert_eq!(
        levels,
        [("inherits", Some("forbid")), ("own", Some("allow"))]
    );
}

/// `[lints.rust]` entries and the level cargo leaves `dead_code` at.
const BY_PRIORITY: &[(&str, &str)] = &[
    // The group is passed after `dead_code`, which has the lower priority.
    (
        "unused = \"allow\"\ndead_code = { level = \"warn\", priority = -1 }",
        "allow",
    ),
    (
        "unused = { level = \"allow\", priority = -1 }\ndead_code = \"warn\"",
        "warn",
    ),
    // At the same priority cargo passes the lint after its group, but
    // nothing lifts a `forbid`.
    ("unused = \"allow\"\ndead_code = \"warn\"", "warn"),
    ("unused = \"deny\"\ndead_code = \"allow\"", "allow"),
    ("unused = \"forbid\"\ndead_code = \"allow\"", "forbid"),
    (
        "unused = { level = \"forbid\", priority = -1 }\ndead_code = \"allow\"",
        "forbid",
    ),
    ("unused = \"warn\"", "warn"),
    // rustc and cargo take `dead-code` for `dead_code`.
    ("dead-code = \"allow\"", "allow"),
    ("unused = \"allow\"\ndead-code = \"warn\"", "warn"),
    // Both spellings: the higher priority, as cargo passes it last; at the
    // same one the more permissive, which only withholds findings.
    (
        "dead-code = { level = \"allow\", priority = -1 }\ndead_code = { level = \"warn\", priority = 1 }",
        "warn",
    ),
    (
        "dead-code = { level = \"warn\", priority = -1 }\ndead_code = { level = \"allow\", priority = 1 }",
        "allow",
    ),
    (
        "dead_code = { level = \"allow\", priority = -1 }\ndead-code = { level = \"warn\", priority = 1 }",
        "warn",
    ),
    ("dead-code = \"warn\"\ndead_code = \"allow\"", "allow"),
    ("dead-code = \"allow\"\ndead_code = \"warn\"", "allow"),
];

#[test]
fn the_entry_of_higher_priority_decides_the_level_of_dead_code() {
    for (entries, expected) in BY_PRIORITY {
        let dir = workspace();
        let manifest = format!(
            "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lints.rust]\n{entries}\n"
        );
        write(
            dir.path(),
            &[("Cargo.toml", manifest.as_str()), ("src/lib.rs", "")],
        );
        let read = read(dir.path(), None).expect("cargo answers");
        let levels: Vec<_> = read
            .packages
            .iter()
            .map(|p| p.dead_code.as_deref())
            .collect();
        assert_eq!(levels, [Some(*expected)], "{entries}");
    }
}

#[test]
fn without_a_manifest_there_is_nothing_to_ask() {
    // A temporary directory may lie below a project; nothing lies above `/`.
    assert!(!Path::new("/Cargo.toml").exists());
    assert_eq!(read(Path::new("/"), None), Err(NO_MANIFEST.to_string()));
}

#[test]
fn a_manifest_cargo_rejects_is_an_error() {
    let dir = workspace();
    write(
        dir.path(),
        &[("Cargo.toml", "[package]\nname = \n"), ("src/lib.rs", "")],
    );
    let error = read(dir.path(), None).expect_err("cargo rejects it");
    assert!(error.starts_with("cargo metadata failed"), "{error}");
}

#[test]
fn a_run_over_one_file_names_it_as_given() {
    let dir = workspace();
    write(
        dir.path(),
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"one\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("src/main.rs", "fn main() {}"),
        ],
    );
    let file = dir.path().join("src/main.rs");
    let read = read(&file, Some("given/main.rs")).expect("cargo answers");
    assert_eq!(
        targets(&read),
        [(String::new(), TargetKind::Bin, "given/main.rs".to_string())]
    );
    // Its place in the package, whatever name it was given.
    let alone = Some(("given/main.rs".to_string(), "src/main.rs".to_string()));
    assert_eq!(read.alone, alone);
    // A link stands where it is written, not where it leads.
    #[cfg(unix)]
    {
        write(dir.path(), &[("extra/mod.txt", ""), ("tests/other.rs", "")]);
        std::os::unix::fs::symlink("../extra/mod.txt", dir.path().join("tests/smoke.rs")).unwrap();
        let linked = crate::adapters::source::cargo_metadata::read(
            &dir.path().join("tests/smoke.rs"),
            Some("t.rs"),
        );
        let alone = Some(("t.rs".to_string(), "tests/smoke.rs".to_string()));
        assert_eq!(linked.expect("cargo answers").alone, alone);
    }
}

#[test]
fn a_run_over_one_file_takes_the_lint_level_of_the_nearest_package() {
    let lints = |name: &str, level: &str| {
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lints.rust]\ndead_code = \"{level}\"\n"
        )
    };
    for (outer, inner, expected) in [("warn", "allow", "allow"), ("allow", "warn", "warn")] {
        let dir = workspace();
        let root = format!(
            "{}\n[workspace]\nmembers = [\"m\"]\n",
            lints("outer", outer)
        );
        write(
            dir.path(),
            &[
                ("Cargo.toml", root.as_str()),
                ("src/lib.rs", ""),
                ("m/Cargo.toml", lints("inner", inner).as_str()),
                ("m/src/lib.rs", ""),
            ],
        );
        let file = dir.path().join("m/src/lib.rs");
        let read = read(&file, Some("m/src/lib.rs")).expect("cargo answers");
        let holding = read
            .packages
            .iter()
            .filter(|p| p.dir.as_deref() == Some(""));
        let levels: Vec<_> = holding.filter_map(|p| p.dead_code.as_deref()).collect();
        assert_eq!(levels, [expected], "{outer} around {inner}");
    }
}
