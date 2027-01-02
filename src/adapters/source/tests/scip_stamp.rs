//! A stamp of what an index was made from, by content: an index restored from
//! a cache is older than a fresh checkout by its time, not by what it says.

use super::scip_bytes::{address, document, index};
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip::ScipIndex;
use crate::adapters::source::scip_inputs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// A project `here` with `src/lib.rs` and an index of it, older than the file.
pub(super) fn project() -> (tempfile::TempDir, PathBuf, String) {
    let dir = tempfile::Builder::new()
        .prefix("scip_")
        .tempdir()
        .expect("a directory");
    let here = dir.path().join("here");
    std::fs::create_dir_all(here.join("src")).expect("a directory");
    std::fs::write(here.join("src/lib.rs"), "pub fn f() {}").expect("write");
    package(&here, "here");
    let path = here.join("index.scip");
    let bytes = index(&address(&here), &[document("src/lib.rs", &[])]);
    std::fs::write(&path, bytes).expect("write");
    later(&here.join("src/lib.rs"), 0);
    later(&path, 1);
    let path = path.display().to_string();
    (dir, here, path)
}

/// A manifest of the package `name` at `dir` and a lock file that lists it,
/// both older than anything written later.
pub(super) fn package(dir: &Path, name: &str) {
    let manifest =
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    std::fs::write(dir.join("Cargo.toml"), manifest).expect("write");
    lock(dir, &[name]);
    later(&dir.join("Cargo.toml"), 0);
}

/// A lock file at `dir` that lists the `packages`, each at version 0.1.0.
pub(super) fn lock(dir: &Path, packages: &[&str]) {
    let entries = packages
        .iter()
        .map(|name| format!("\n[[package]]\nname = \"{name}\"\nversion = \"0.1.0\"\n"));
    let text: String = std::iter::once("version = 4\n".to_string())
        .chain(entries)
        .collect();
    std::fs::write(dir.join("Cargo.lock"), text).expect("write");
    later(&dir.join("Cargo.lock"), 0);
}

/// Why the index at `path` is not used, where a stamp beside it says it
/// cannot vouch for it.
pub(super) fn refused(path: &str, root: &Path) -> Vec<String> {
    let paths = [path.to_string()];
    let read = ScipIndex::read(&paths, root, &collect_rust_files(root), None);
    read.expect("an index").refused
}

/// Set the time of `path` to `seconds` from now.
pub(super) fn later(path: &Path, seconds: u64) {
    let file = std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open");
    let time = SystemTime::now() + Duration::from_secs(seconds);
    file.set_modified(time).expect("set the time");
}

pub(super) fn outdated(path: &str, root: &Path) -> Vec<String> {
    let paths = [path.to_string()];
    let read = ScipIndex::read(&paths, root, &collect_rust_files(root), None);
    read.expect("an index").outdated
}

/// Write another index of `here` at `path`, one that also knows `extra`,
/// `seconds` from now.
pub(super) fn index_again(here: &Path, path: &str, extra: &str, seconds: u64) {
    let other = index(
        &address(here),
        &[document("src/lib.rs", &[]), document(extra, &[])],
    );
    std::fs::write(path, other).expect("write");
    later(Path::new(path), seconds);
}

pub(super) fn stamp(path: &str, root: &Path) -> Result<Vec<String>, String> {
    scip_inputs::stamp(&[path.to_string()], root, &collect_rust_files(root))
}

#[test]
fn a_stamp_keeps_an_index_fresh_whose_inputs_only_got_newer() {
    let (_dir, here, path) = project();
    assert_eq!(stamp(&path, &here), Ok(vec![format!("{path}.stamp")]));
    // A checkout writes every file anew; the index comes from a cache.
    later(&here.join("src/lib.rs"), 5);
    assert!(outdated(&path, &here).is_empty());
    std::fs::remove_file(format!("{path}.stamp")).expect("remove");
    assert_eq!(outdated(&path, &here), ["src/lib.rs"]);
}

#[test]
fn a_changed_file_breaks_the_stamp_whatever_the_times() {
    // Newer than the index; or older, where the index is a copy (`cp`).
    for index_written_later in [false, true] {
        let (_dir, here, path) = project();
        stamp(&path, &here).expect("stamped");
        std::fs::write(here.join("src/lib.rs"), "pub fn g() {}").expect("write");
        later(&here.join("src/lib.rs"), 5);
        if index_written_later {
            later(Path::new(&path), 10);
        }
        assert_eq!(
            outdated(&path, &here),
            ["src/lib.rs"],
            "{index_written_later}"
        );
    }
}

#[test]
fn a_new_input_breaks_the_stamp() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    std::fs::create_dir(here.join(".cargo")).expect("a directory");
    std::fs::write(here.join(".cargo/config.toml"), "").expect("write");
    later(&here.join(".cargo/config.toml"), 5);
    assert_eq!(outdated(&path, &here), [".cargo/config.toml"]);
}

#[test]
fn an_outdated_index_is_not_stamped() {
    let (_dir, here, path) = project();
    later(&here.join("src/lib.rs"), 5);
    let refused = stamp(&path, &here).expect_err("refused");
    assert!(refused.contains("src/lib.rs"), "{refused}");
    assert!(!Path::new(&format!("{path}.stamp")).exists());
}

#[test]
fn the_lock_file_and_the_toolchain_count_as_inputs() {
    for name in ["Cargo.lock", "rust-toolchain.toml"] {
        let (_dir, here, path) = project();
        std::fs::write(here.join(name), "").expect("write");
        later(&here.join(name), 5);
        assert_eq!(outdated(&path, &here), [name]);
    }
}

#[test]
fn a_vanished_input_breaks_the_stamp() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("rust-toolchain.toml"), "").expect("write");
    later(&here.join("rust-toolchain.toml"), 0);
    stamp(&path, &here).expect("stamped");
    std::fs::remove_file(here.join("rust-toolchain.toml")).expect("remove");
    later(&here.join("src/lib.rs"), 5);
    assert_eq!(outdated(&path, &here), ["rust-toolchain.toml"]);
}

#[test]
fn a_document_gone_since_outdates_the_index_and_a_file_it_does_not_know_does_not() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("src/old.rs"), "").expect("write");
    later(&here.join("src/old.rs"), 0);
    let bytes = index(
        &address(&here),
        &[document("src/lib.rs", &[]), document("src/old.rs", &[])],
    );
    std::fs::write(&path, bytes).expect("write");
    later(Path::new(&path), 1);
    stamp(&path, &here).expect("stamped");
    std::fs::remove_file(here.join("src/old.rs")).expect("remove");
    // No `mod` names it, or a document would have changed, and it is no
    // target: the index says nothing about it, and the analysis judges what
    // it uses by names.
    std::fs::write(here.join("src/new.rs"), "").expect("write");
    later(&here.join("src/new.rs"), 2);
    later(Path::new(&path), 5);
    assert_eq!(outdated(&path, &here), ["src/old.rs"]);
}

#[cfg(unix)]
#[test]
fn a_retargeted_link_breaks_the_stamp() {
    // An index lists where a link led (`src/one/mod.rs`), not the link: the
    // stamp keeps where each link to a document points.
    for folder in [true, false] {
        let (_dir, here, path) = project();
        let (one, two, link) = match folder {
            true => ("one", "two", "src/driver"),
            false => ("one.rs", "two.rs", "src/driver.rs"),
        };
        for target in [one, two] {
            let at = here.join("src").join(target);
            match folder {
                true => std::fs::create_dir_all(at).expect("a directory"),
                false => std::fs::write(at, "").expect("write"),
            }
        }
        std::os::unix::fs::symlink(one, here.join(link)).expect("a link");
        let listed = match folder {
            true => "src/one/mod.rs",
            false => "src/one.rs",
        };
        std::fs::write(here.join(listed), "").expect("write");
        let bytes = index(
            &address(&here),
            &[document("src/lib.rs", &[]), document(listed, &[])],
        );
        std::fs::write(&path, bytes).expect("write");
        later(Path::new(&path), 1);
        // A link to no document changes nothing the index says, nor one in a
        // build's output folder.
        std::os::unix::fs::symlink("/nonexistent", here.join("result")).expect("a link");
        std::fs::create_dir_all(here.join("fuzz/target")).expect("a directory");
        std::fs::write(here.join("fuzz/target/CACHEDIR.TAG"), "").expect("write");
        std::os::unix::fs::symlink("../../src", here.join("fuzz/target/src")).expect("a link");
        stamp(&path, &here).expect("stamped");
        std::fs::remove_file(here.join("result")).expect("remove");
        std::os::unix::fs::symlink("/elsewhere", here.join("result")).expect("a link");
        let built = here.join("fuzz/target/src");
        std::fs::remove_file(&built).expect("remove");
        std::os::unix::fs::symlink("../..", built).expect("a link");
        assert!(outdated(&path, &here).is_empty(), "{link}");
        std::fs::remove_file(here.join(link)).expect("remove");
        std::os::unix::fs::symlink(two, here.join(link)).expect("a link");
        assert_eq!(outdated(&path, &here), [format!("{link} (link)")]);
    }
}

#[test]
fn settings_at_a_virtual_workspace_s_root_and_above_it_break_the_stamp() {
    // The root holds no package: cargo reads `.cargo/config.toml` there and
    // in every folder above it all the same.
    for above in [false, true] {
        let (_dir, here, path) = project();
        let manifest = std::fs::read_to_string(here.join("Cargo.toml")).expect("read");
        let first = here.join("first");
        std::fs::create_dir_all(first.join("src")).expect("a directory");
        std::fs::rename(here.join("src/lib.rs"), first.join("src/lib.rs")).expect("move");
        std::fs::write(first.join("Cargo.toml"), manifest).expect("write");
        later(&first.join("Cargo.toml"), 0);
        std::fs::write(
            here.join("Cargo.toml"),
            "[workspace]\nmembers = [\"first\"]\n",
        )
        .expect("write");
        later(&here.join("Cargo.toml"), 0);
        let bytes = index(&address(&here), &[document("first/src/lib.rs", &[])]);
        std::fs::write(&path, bytes).expect("write");
        later(Path::new(&path), 1);
        stamp(&path, &here).expect("stamped");
        let folder = match above {
            true => here.parent().expect("a folder").join(".cargo"),
            false => here.join(".cargo"),
        };
        std::fs::create_dir_all(&folder).expect("a directory");
        std::fs::write(folder.join("config.toml"), "").expect("write");
        later(&folder.join("config.toml"), 5);
        let outdated = outdated(&path, &here);
        let named = outdated
            .iter()
            .any(|name| name.ends_with(".cargo/config.toml"));
        assert!(named, "{above}: {outdated:?}");
    }
}
