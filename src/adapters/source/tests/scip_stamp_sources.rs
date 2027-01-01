//! An index is used only where it was made for the whole workspace: one
//! made for a member lists that member's code alone, and a change in another
//! member gives its names another meaning unseen. Made at the workspace, its
//! documents are the code of every member; a document it lists that is gone
//! outdates it, with or without cargo.

use super::scip_stamp::{later, lock, outdated, package, project, refused, stamp};
use super::scip_stamp_trust::index_of;
use std::path::Path;

/// A workspace at `here` of `first` and `second`, its manifest as given.
fn two_members(here: &Path, manifest: &str) {
    for member in ["first", "second"] {
        let dir = here.join(member);
        std::fs::create_dir_all(dir.join("src")).expect("a directory");
        std::fs::write(dir.join("src/lib.rs"), "").expect("write");
        package(&dir, member);
        std::fs::remove_file(dir.join("Cargo.lock")).expect("remove");
        later(&dir.join("src/lib.rs"), 0);
    }
    std::fs::write(here.join("Cargo.toml"), manifest).expect("write");
    later(&here.join("Cargo.toml"), 0);
    lock(here, &["first", "second"]);
}

const WORKSPACES: [&str; 4] = [
    "[workspace]\nmembers = [\"first\", \"second\"]\n",
    "[ workspace ]\nmembers = [\"first\", \"second\"]\n",
    "workspace.members = [\"first\", \"second\"]\n",
    // A member `members` names is one, though `exclude` holds it.
    "[workspace]\nmembers = [\"first\", \"second\"]\nexclude = [\"first\"]\n",
];

const MEMBERS: [&str; 2] = ["first/src/lib.rs", "second/src/lib.rs"];

/// A workspace of two members, as `manifest` writes it, with an index made at
/// the workspace (`Some`) or in `first` (`None`); the folder it was made in.
fn indexed_workspace(here: &Path, path: &str, manifest: &str, at_top: bool) -> std::path::PathBuf {
    std::fs::remove_file(here.join("src/lib.rs")).expect("remove");
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    two_members(here, manifest);
    match at_top {
        true => {
            index_of(here, path, &MEMBERS);
            here.to_path_buf()
        }
        false => {
            let first = here.join("first");
            index_of(&first, path, &["src/lib.rs"]);
            first
        }
    }
}

#[test]
fn an_index_made_for_a_member_is_not_used_however_the_workspace_is_written() {
    for manifest in WORKSPACES {
        let (_dir, here, path) = project();
        let first = indexed_workspace(&here, &path, manifest, false);
        let why = refused(&path, &first);
        assert!(
            why.len() == 1 && why[0].contains("a part of the workspace"),
            "{manifest}: {why:?}"
        );
        let said = stamp(&path, &first).expect_err("refused");
        assert!(
            said.contains("a part of the workspace"),
            "{manifest}: {said}"
        );
    }
}

#[test]
fn a_member_its_workspace_key_places_elsewhere_is_a_part() {
    let (_dir, here, path) = project();
    let first = indexed_workspace(&here, &path, WORKSPACES[0], false);
    let ws = here.join("ws");
    std::fs::create_dir_all(&ws).expect("a directory");
    let members = "[workspace]\nmembers = [\"../first\", \"../second\"]\n";
    std::fs::write(ws.join("Cargo.toml"), members).expect("write");
    std::fs::write(here.join("Cargo.toml"), "").expect("write");
    let manifest = std::fs::read_to_string(first.join("Cargo.toml")).expect("read");
    // Under `[package]`, or `[project]`, the older name cargo still reads.
    for table in ["[package]\n", "[project]\n"] {
        let keyed = format!("{table}workspace = \"../ws\"\n");
        let manifest = manifest.replace("[package]\n", &keyed);
        std::fs::write(first.join("Cargo.toml"), manifest).expect("write");
        later(&ws.join("Cargo.toml"), 0);
        later(&here.join("Cargo.toml"), 0);
        later(&first.join("Cargo.toml"), 0);
        let why = refused(&path, &first);
        assert!(
            why.len() == 1 && why[0].contains("a part of the workspace"),
            "{table}: {why:?}"
        );
    }
}

#[test]
fn an_excluded_package_is_a_workspace_of_its_own() {
    let (_dir, here, path) = project();
    let manifest = std::fs::read_to_string(here.join("Cargo.toml")).expect("read");
    let manifest = format!("{manifest}[workspace]\nexclude = [\"sub\"]\n");
    std::fs::write(here.join("Cargo.toml"), manifest).expect("write");
    let sub = here.join("sub");
    std::fs::create_dir_all(sub.join("src")).expect("a directory");
    std::fs::write(sub.join("src/lib.rs"), "").expect("write");
    later(&sub.join("src/lib.rs"), 0);
    package(&sub, "sub");
    index_of(&sub, &path, &["src/lib.rs"]);
    assert!(refused(&path, &sub).is_empty());
    stamp(&path, &sub).expect("stamped");
}

#[test]
fn a_stamp_covers_the_code_and_settings_of_every_member() {
    for (changed, text) in [
        ("second/src/lib.rs", "pub fn changed() {}"),
        ("second/Cargo.toml", "[package]\nname = \"second\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[features]\ndefault = []\n"),
        // A new target: a test may call what looked unused, a build script
        // set a `cfg`.
        ("second/tests/smoke.rs", "#[test] fn t() {}"),
        ("second/build.rs", "fn main() {}"),
    ] {
        let (_dir, here, path) = project();
        let top = indexed_workspace(&here, &path, WORKSPACES[0], true);
        stamp(&path, &top).unwrap_or_else(|e| panic!("{changed}: {e}"));
        let file = here.join(changed);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a directory");
        std::fs::write(file, text).expect("write");
        // Analysed from the member or from the workspace alike.
        for root in [top.clone(), here.join("first")] {
            let found = outdated(&path, &root);
            assert!(
                found.len() == 1 && found[0].ends_with(changed),
                "{changed}: {found:?}"
            );
        }
    }
}

#[test]
fn without_a_stamp_every_member_counts_by_its_time() {
    for changed in ["second/src/lib.rs", "second/Cargo.toml"] {
        let (_dir, here, path) = project();
        let top = indexed_workspace(&here, &path, WORKSPACES[0], true);
        assert!(outdated(&path, &top).is_empty(), "{changed}");
        later(&here.join(changed), 3);
        let found = outdated(&path, &top);
        assert!(
            found.iter().any(|f| f.ends_with(changed)),
            "{changed}: {found:?}"
        );
    }
}

#[test]
fn without_a_stamp_a_new_target_outdates_the_index() {
    // Analysed from `first`, the new file is in no set the analysis has.
    for new in [
        "second/build.rs",
        "second/tests/smoke.rs",
        "second/src/bin/extra.rs",
        "second/examples/hello/main.rs",
    ] {
        let (_dir, here, path) = project();
        indexed_workspace(&here, &path, WORKSPACES[0], true);
        let file = here.join(new);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a directory");
        std::fs::write(&file, "fn main() {}").expect("write");
        later(&file, 3);
        let found = outdated(&path, &here.join("first"));
        assert!(found.iter().any(|f| f.ends_with(new)), "{new}: {found:?}");
    }
}

#[test]
fn without_a_stamp_a_listed_module_in_a_folder_named_target_counts() {
    // Only the project's own `target` folder holds what a build wrote.
    let (_dir, here, path) = project();
    indexed_workspace(&here, &path, WORKSPACES[0], true);
    let part = here.join("second/src/target/part.rs");
    std::fs::create_dir_all(part.parent().expect("a folder")).expect("a directory");
    std::fs::write(&part, "").expect("write");
    let listed = [MEMBERS[0], MEMBERS[1], "second/src/target/part.rs"];
    index_of(&here, &path, &listed);
    later(&part, 3);
    for root in [here.clone(), here.join("first")] {
        let found = outdated(&path, &root);
        assert!(
            found.iter().any(|f| f.ends_with("target/part.rs")),
            "{found:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn without_a_stamp_a_linked_manifest_counts_by_its_target() {
    let (_dir, here, path) = project();
    let top = indexed_workspace(&here, &path, WORKSPACES[0], true);
    let manifest = here.join("second/Cargo.toml");
    let real = here.join("second/real.toml");
    std::fs::rename(&manifest, &real).expect("move");
    std::os::unix::fs::symlink(&real, &manifest).expect("a link");
    later(Path::new(&path), 2);
    assert!(outdated(&path, &top).is_empty());
    later(&real, 4);
    let found = outdated(&path, &top);
    assert!(
        found.iter().any(|f| f.ends_with("second/Cargo.toml")),
        "{found:?}"
    );
}

#[test]
fn a_document_gone_before_the_first_stamp_is_not_stamped_over() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("src/driver.rs"), "").expect("write");
    later(&here.join("src/driver.rs"), 0);
    index_of(&here, &path, &["src/lib.rs", "src/driver.rs"]);
    // Moved to `src/driver/mod.rs`, which `mod driver;` now loads.
    std::fs::remove_file(here.join("src/driver.rs")).expect("remove");
    assert_eq!(outdated(&path, &here), ["src/driver.rs"]);
    let said = stamp(&path, &here).expect_err("refused");
    assert!(said.contains("src/driver.rs"), "{said}");
}

#[test]
fn a_document_gone_outdates_an_unstamped_index_without_cargo_too() {
    let (_dir, here, path) = project();
    std::fs::create_dir(here.join("tests")).expect("a directory");
    std::fs::write(here.join("tests/gone.rs"), "").expect("write");
    later(&here.join("tests/gone.rs"), 0);
    // A file a build writes into its target folder is gone after a clean.
    index_of(
        &here,
        &path,
        &[
            "src/lib.rs",
            "tests/gone.rs",
            "target/debug/build/x/out/gen.rs",
        ],
    );
    std::fs::remove_file(here.join("tests/gone.rs")).expect("remove");
    // Nothing for cargo to read: the index alone says what is gone.
    std::fs::remove_file(here.join("Cargo.lock")).expect("remove");
    assert_eq!(outdated(&path, &here), ["tests/gone.rs"]);
}

#[test]
fn a_member_outside_the_indexed_folder_refuses_the_stamp() {
    // `members = ["first", "../second"]`: an indexer lists no file of
    // `second`, so a module of it could change unseen.
    let (_dir, here, path) = project();
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    let ws = here.join("ws");
    let first = ws.join("first");
    let second = here.join("second");
    for (dir, name) in [(&first, "first"), (&second, "second")] {
        std::fs::create_dir_all(dir.join("src")).expect("a directory");
        std::fs::write(dir.join("src/lib.rs"), "").expect("write");
        package(dir, name);
        std::fs::remove_file(dir.join("Cargo.lock")).expect("remove");
        later(&dir.join("src/lib.rs"), 0);
    }
    let keyed = std::fs::read_to_string(second.join("Cargo.toml")).expect("read");
    let keyed = keyed.replace("[package]\n", "[package]\nworkspace = \"../ws\"\n");
    std::fs::write(second.join("Cargo.toml"), keyed).expect("write");
    later(&second.join("Cargo.toml"), 0);
    let members = "[workspace]\nmembers = [\"first\", \"../second\"]\n";
    std::fs::write(ws.join("Cargo.toml"), members).expect("write");
    later(&ws.join("Cargo.toml"), 0);
    lock(&ws, &["first", "second"]);
    index_of(&ws, &path, &["first/src/lib.rs"]);
    let said = stamp(&path, &ws).expect_err("refused");
    assert!(said.contains("outside the indexed folder"), "{said}");
}
