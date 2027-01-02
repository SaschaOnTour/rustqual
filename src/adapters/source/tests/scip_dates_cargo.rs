//! An index without a stamp is judged by the targets cargo names, where it
//! was asked: a new build script in a member folder the walk passes over
//! (`sub/target`, a hidden one) outdates it, a file in `tests/` where
//! `autotests = false` does not.

use super::scip_stamp::{later, lock, package, project, stamp};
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

/// The ways code of a workspace at `ws` lies outside it: a member beside it,
/// a member folder linking there, a library root there.
#[cfg(unix)]
const OUTSIDE: [&str; 3] = ["beside", "linked", "library"];

/// A workspace at `here/ws` of `first` and `second`, `second`'s code outside
/// `ws` as `how` says, indexed at `ws`; `ws`.
#[cfg(unix)]
fn with_code_outside(here: &Path, path: &str, how: &str) -> std::path::PathBuf {
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    let ws = here.join("ws");
    let (second, member) = match how {
        "library" => (ws.join("second"), "second"),
        "linked" => (here.join("second"), "second"),
        _ => (here.join("second"), "../second"),
    };
    for (dir, name) in [(&ws.join("first"), "first"), (&second, "second")] {
        written_later(&dir.join("src/lib.rs"), "", 0);
        package(dir, name);
        std::fs::remove_file(dir.join("Cargo.lock")).expect("remove");
    }
    let more = match how {
        "library" => {
            written_later(&here.join("liboutdir/lib.rs"), "mod imp;", 0);
            "[lib]\npath = \"../../liboutdir/lib.rs\"\n"
        }
        _ => "",
    };
    let manifest = std::fs::read_to_string(second.join("Cargo.toml")).expect("read");
    let manifest = format!("{manifest}{more}");
    // Beside the workspace, a member names it; a linked one is found through
    // its link's path.
    let manifest = match how {
        "beside" => manifest.replace("[package]\n", "[package]\nworkspace = \"../ws\"\n"),
        _ => manifest,
    };
    std::fs::write(second.join("Cargo.toml"), manifest).expect("write");
    later(&second.join("Cargo.toml"), 0);
    if how == "linked" {
        std::os::unix::fs::symlink("../second", ws.join("second")).expect("a link");
    }
    let members = format!("[workspace]\nmembers = [\"first\", \"{member}\"]\n");
    std::fs::write(ws.join("Cargo.toml"), members).expect("write");
    later(&ws.join("Cargo.toml"), 0);
    lock(&ws, &["first", "second"]);
    index_of(&ws, path, &["first/src/lib.rs"]);
    ws
}

#[cfg(unix)]
#[test]
fn code_of_the_workspace_outside_the_indexed_folder_keeps_the_index_from_use() {
    // An indexer lists no file there, so a module of it could change unseen:
    // a stamp is refused, and an index without one is not used.
    for how in OUTSIDE {
        let (_dir, here, path) = project();
        let ws = with_code_outside(&here, &path, how);
        let said = stamp(&path, &ws).expect_err(how);
        assert!(said.contains("outside the indexed folder"), "{how}: {said}");
        let first = ws.join("first");
        let cargo = read(&first, None).expect("cargo answers");
        let paths = [path.clone()];
        let analysed = collect_rust_files(&first);
        let read = ScipIndex::read(&paths, &first, &analysed, Some(&cargo.built_from));
        let refused = read.expect("an index").refused;
        assert!(
            refused
                .iter()
                .any(|why| why.contains("outside the indexed folder")),
            "{how}: {refused:?}"
        );
    }
}

#[test]
fn an_index_of_a_nested_workspace_is_not_judged_by_the_outer_one_s_targets() {
    // `fuzz` is a workspace of its own inside the analysed package, indexed
    // on its own: cargo's answer for the analysis is the outer package's,
    // whose code lies outside `fuzz` and says nothing about its index.
    let (_dir, here, _path) = project();
    let fuzz = here.join("fuzz");
    written_later(&fuzz.join("src/lib.rs"), "", 0);
    let manifest = "[package]\nname = \"fuzz\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\nmembers = [\".\"]\n";
    std::fs::write(fuzz.join("Cargo.toml"), manifest).expect("write");
    later(&fuzz.join("Cargo.toml"), 0);
    lock(&fuzz, &["fuzz"]);
    let path = fuzz.join("index.scip").display().to_string();
    index_of(&fuzz, &path, &["src/lib.rs"]);
    let cargo = read(&here, None).expect("cargo answers");
    let paths = [path.clone()];
    let analysed = collect_rust_files(&here);
    let read = ScipIndex::read(&paths, &here, &analysed, Some(&cargo.built_from));
    let read = read.expect("an index");
    assert!(read.refused.is_empty(), "{:?}", read.refused);
}

#[cfg(unix)]
#[test]
fn code_outside_the_index_of_a_nested_workspace_keeps_it_from_use_in_a_run_around_it() {
    // The analysis is of the package around `ws`: cargo answers for that
    // one, and the index's own workspace is asked instead.
    for how in OUTSIDE {
        let (_dir, here, path) = project();
        let ws = with_code_outside(&here, &path, how);
        written_later(&here.join("src/lib.rs"), "pub fn f() {}", 0);
        package(&here, "here");
        let cargo = read(&here, None).expect("cargo answers");
        let paths = [path.clone()];
        let analysed = collect_rust_files(&here);
        let read = ScipIndex::read(&paths, &here, &analysed, Some(&cargo.built_from));
        let refused = read.expect("an index").refused;
        let said = |why: &String| why.contains("outside the indexed folder");
        assert!(
            refused.iter().any(said),
            "{how}: {refused:?} {}",
            ws.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn a_manifest_or_a_root_that_links_out_of_the_indexed_folder_is_no_code_there() {
    // A manifest's folder is the package's, and what it says counts as a
    // setting; a root's modules lie beside the name it is built by, its own
    // contents are read through the link.
    for file in ["Cargo.toml", "src/lib.rs"] {
        let (dir, here, path) = project();
        linked_out(&dir.path().join("elsewhere"), &here, file);
        let cargo = read(&here, None).expect("cargo answers");
        let paths = [path.clone()];
        let analysed = collect_rust_files(&here);
        let read = ScipIndex::read(&paths, &here, &analysed, Some(&cargo.built_from));
        let read = read.expect("an index");
        assert!(read.refused.is_empty(), "{file}: {:?}", read.refused);
        assert!(stamp(&path, &here).is_ok(), "{file}");
    }
}

/// `file` of the project at `here` moved to `elsewhere` and linked back.
#[cfg(unix)]
fn linked_out(elsewhere: &Path, here: &Path, file: &str) {
    std::fs::create_dir_all(elsewhere).expect("a directory");
    let name = elsewhere.join(file.replace('/', "_"));
    std::fs::rename(here.join(file), &name).expect("move");
    std::os::unix::fs::symlink(&name, here.join(file)).expect("a link");
}

#[test]
fn the_dates_of_a_nested_workspace_s_index_go_by_cargo_s_answer_there() {
    // `nested` is a workspace of its own inside the analysed package: its
    // library in a hidden folder the walk passes over counts, a file in
    // `tests/` no target builds (`autotests = false`) does not.
    let (_dir, here, _path) = project();
    let nested = here.join("nested");
    written_later(&nested.join(".private/pick.rs"), "", 0);
    let manifest = "[package]\nname = \"inner\"\nversion = \"0.1.0\"\nedition = \"2021\"\nautotests = false\n[lib]\npath = \".private/pick.rs\"\n[workspace]\nmembers = [\".\"]\n";
    std::fs::write(nested.join("Cargo.toml"), manifest).expect("write");
    later(&nested.join("Cargo.toml"), 0);
    lock(&nested, &["inner"]);
    let path = nested.join("index.scip").display().to_string();
    // The index lists another file: an indexer lists where a linked root
    // leads, or nothing for a root that is no `.rs` file.
    written_later(&nested.join("keep.rs"), "", 0);
    index_of(&nested, &path, &["keep.rs"]);
    written_later(&nested.join(".private/pick.rs"), "pub fn pick() {}", 5);
    written_later(&nested.join("tests/unused.rs"), "", 5);
    let cargo = read(&here, None).expect("cargo answers");
    let unbuilt = |file: &std::path::PathBuf| !file.ends_with("tests/unused.rs");
    let analysed: Vec<_> = collect_rust_files(&here)
        .into_iter()
        .filter(unbuilt)
        .collect();
    let paths = [path.clone()];
    let read = ScipIndex::read(&paths, &here, &analysed, Some(&cargo.built_from));
    let outdated = read.expect("an index").outdated;
    let named = |end: &str| outdated.iter().any(|name| name.ends_with(end));
    assert!(named("pick.rs") && !named("unused.rs"), "{outdated:?}");
}
