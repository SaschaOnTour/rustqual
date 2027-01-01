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
    let path = here.join("index.scip");
    let bytes = index(&address(&here), &[document("src/lib.rs", &[])]);
    std::fs::write(&path, bytes).expect("write");
    later(&here.join("src/lib.rs"), 0);
    later(&path, 1);
    let path = path.display().to_string();
    (dir, here, path)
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
    let read = ScipIndex::read(&paths, root, &collect_rust_files(root));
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
fn another_index_breaks_the_stamp() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    index_again(&here, &path, "src/x.rs", 1);
    later(&here.join("src/lib.rs"), 5);
    assert_eq!(outdated(&path, &here), ["src/lib.rs"]);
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
fn a_file_written_after_the_stamp_or_gone_since_outdates_the_index() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("src/old.rs"), "").expect("write");
    stamp(&path, &here).expect("stamped");
    std::fs::remove_file(here.join("src/old.rs")).expect("remove");
    std::fs::create_dir(here.join("tests")).expect("a directory");
    std::fs::write(here.join("tests/new.rs"), "").expect("write");
    later(&here.join("tests/new.rs"), 2);
    later(Path::new(&path), 5);
    assert_eq!(outdated(&path, &here), ["src/old.rs", "tests/new.rs"]);
}
