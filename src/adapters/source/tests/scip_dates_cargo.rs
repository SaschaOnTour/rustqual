//! An index without a stamp is judged by the targets cargo names, where it
//! was asked: a new build script in a member folder the walk passes over
//! (`sub/target`, a hidden one) outdates it, a file in `tests/` where
//! `autotests = false` does not.

use super::scip_stamp::{later, lock, package, project};
use super::scip_stamp_trust::index_of;
use crate::adapters::source::cargo_metadata::read;
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip::ScipIndex;
use crate::config::Config;
use std::path::Path;

/// Why the index at `path` is outdated for an analysis of `root`, with what
/// cargo says for it (a file: named `display`).
fn outdated_with_cargo(path: &str, root: &Path, display: Option<&str>) -> Vec<String> {
    let cargo = read(root, display).expect("cargo answers");
    let analysed = match root.is_dir() {
        true => collect_rust_files(root),
        false => vec![root.to_path_buf()],
    };
    let paths = [path.to_string()];
    let read = ScipIndex::read(&paths, root, &analysed, Some(&cargo.built_from));
    read.expect("an index").outdated
}

/// Write `text` at `path`, `seconds` from now.
fn written_later(path: &Path, text: &str, seconds: u64) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a directory");
    std::fs::write(path, text).expect("write");
    later(path, seconds);
}

/// A workspace at `here` of `first` and a member at `member`, indexed at
/// `here`, with a new `build.rs` in the member; the folder of `first`.
fn with_a_new_build_script(here: &Path, path: &str, member: &str) -> std::path::PathBuf {
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    let first = here.join("first");
    let second = here.join(member);
    for (dir, name) in [(&first, "first"), (&second, "second")] {
        written_later(&dir.join("src/lib.rs"), "", 0);
        package(dir, name);
        std::fs::remove_file(dir.join("Cargo.lock")).expect("remove");
    }
    let members = format!("[workspace]\nmembers = [\"first\", \"{member}\"]\n");
    std::fs::write(here.join("Cargo.toml"), members).expect("write");
    later(&here.join("Cargo.toml"), 0);
    lock(here, &["first", "second"]);
    let listed = [
        "first/src/lib.rs".to_string(),
        format!("{member}/src/lib.rs"),
    ];
    let listed: Vec<&str> = listed.iter().map(String::as_str).collect();
    index_of(here, path, &listed);
    written_later(&second.join("build.rs"), "fn main() {}", 3);
    first
}

#[test]
fn without_a_stamp_a_new_build_script_of_a_member_anywhere_outdates_the_index() {
    for member in ["sub/target", ".private", ".top/sub"] {
        let (_dir, here, path) = project();
        let first = with_a_new_build_script(&here, &path, member);
        for root in [here.clone(), first] {
            let found = outdated_with_cargo(&path, &root, None);
            assert!(
                found.iter().any(|f| f.ends_with("build.rs")),
                "{member}: {found:?}"
            );
        }
    }
}

#[test]
fn an_analysis_reads_cargo_before_the_index_and_hands_its_targets_on() {
    let (_dir, here, path) = project();
    let first = with_a_new_build_script(&here, &path, "sub/target");
    let mut config = Config::default();
    config.scip_index = vec![path.clone()];
    config.read_cargo(&first).expect("cargo answers");
    config.read_index(&first).expect("an index");
    let index = config.index.as_ref().expect("an index");
    assert!(
        index.outdated.iter().any(|f| f.ends_with("build.rs")),
        "{:?}",
        index.outdated
    );
}

#[test]
fn with_cargo_s_targets_the_settings_of_a_sister_package_still_count() {
    for setting in ["Cargo.lock", ".cargo/config.toml", "rust-toolchain.toml"] {
        let (_dir, here, path) = project();
        let first = with_a_new_build_script(&here, &path, "second");
        written_later(&here.join("second").join(setting), "", 3);
        let found = outdated_with_cargo(&path, &first, None);
        let name = format!("second/{setting}");
        assert!(
            found.iter().any(|f| f.ends_with(&name)),
            "{setting}: {found:?}"
        );
    }
}

#[test]
fn cargo_s_answer_for_a_nested_project_leaves_the_index_to_the_path_rules() {
    // The index is of the outer package; the analysis of `checks`, a project
    // of its own, is answered for that one, which says nothing about the
    // outer package's targets.
    let (_dir, here, path) = project();
    let checks = here.join("checks");
    written_later(&checks.join("src/lib.rs"), "", 0);
    let manifest =
        "[package]\nname = \"checks\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n";
    std::fs::write(checks.join("Cargo.toml"), manifest).expect("write");
    later(&checks.join("Cargo.toml"), 0);
    lock(&checks, &["checks"]);
    index_of(&here, &path, &["src/lib.rs"]);
    written_later(&here.join("tests/new.rs"), "", 3);
    let found = outdated_with_cargo(&path, &checks, None);
    assert!(
        found.iter().any(|f| f.ends_with("tests/new.rs")),
        "{found:?}"
    );
}

#[test]
fn without_a_stamp_a_file_no_target_builds_leaves_the_index_in_use() {
    // `autotests = false` and the rest: cargo builds the library alone.
    let (_dir, here, path) = project();
    let manifest = std::fs::read_to_string(here.join("Cargo.toml")).expect("read");
    let off = "autotests = false\nautobins = false\nautoexamples = false\nbuild = false\n";
    let manifest = manifest.replace("[package]\n", &format!("[package]\n{off}"));
    std::fs::write(here.join("Cargo.toml"), manifest).expect("write");
    later(&here.join("Cargo.toml"), 0);
    for new in [
        "tests/smoke.rs",
        "tests/suite/main.rs",
        "src/main.rs",
        "src/bin/extra.rs",
        "examples/hello.rs",
        "build.rs",
    ] {
        let file = here.join(new);
        written_later(&file, "fn main() {}", 3);
        let lib = here.join("src/lib.rs");
        let found = outdated_with_cargo(&path, &lib, Some("src/lib.rs"));
        assert!(found.is_empty(), "{new}: {found:?}");
        std::fs::remove_file(&file).expect("remove");
    }
}

#[test]
fn with_cargo_s_targets_a_package_cargo_does_not_list_goes_by_the_paths() {
    // `vendor/foo`, excluded from the workspace, has a new build script.
    let (_dir, here, path) = project();
    let manifest = std::fs::read_to_string(here.join("Cargo.toml")).expect("read");
    let manifest = format!("{manifest}[workspace]\nexclude = [\"vendor/foo\"]\n");
    std::fs::write(here.join("Cargo.toml"), manifest).expect("write");
    later(&here.join("Cargo.toml"), 0);
    let foo = here.join("vendor/foo");
    written_later(&foo.join("src/lib.rs"), "", 0);
    package(&foo, "foo");
    index_of(&here, &path, &["src/lib.rs", "vendor/foo/src/lib.rs"]);
    written_later(&foo.join("build.rs"), "fn main() {}", 3);
    let found = outdated_with_cargo(&path, &here.join("src/lib.rs"), Some("src/lib.rs"));
    assert!(found.iter().any(|f| f.ends_with("build.rs")), "{found:?}");
}
