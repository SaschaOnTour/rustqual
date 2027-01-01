//! When a stamp vouches for an index: only a stamp of this format that
//! fits, of what the index was made from (the documents it lists and the
//! settings cargo reads, through links and hidden folders alike). Anything
//! else where a stamp would be means the times are not to be trusted either.

use super::scip_bytes::{address, document, index};
use super::scip_stamp::{later, lock, outdated, package, project, refused, stamp};
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip::ScipIndex;
use std::path::Path;

fn stamp_of(path: &str) -> String {
    format!("{path}.stamp")
}

/// Write an index of `here` at `path` that lists `documents`, newer than
/// everything so far.
fn index_of(here: &Path, path: &str, documents: &[&str]) {
    let documents: Vec<Vec<u8>> = documents.iter().map(|d| document(d, &[])).collect();
    std::fs::write(path, index(&address(here), &documents)).expect("write");
    later(Path::new(path), 1);
}

#[test]
fn a_file_in_no_stamps_form_is_kept_and_keeps_the_index_from_use() {
    for text in [
        "rustqual SCIP stamp notes\nkeep",
        "rustqual SCIP stamp 1\nhello, no actual stamp\n",
        "rustqual SCIP stamp 3\nkeep",
        "{\"format\": \"rustqual SCIP stamp\", \"version\": 4}",
        "{}",
        // The form, but not what a stamp holds.
        "{\"format\": \"rustqual SCIP stamp\", \"version\": 3, \"index\": \"0000000000000000-1\", \"base\": \"\", \"documents\": [], \"settings\": {}}",
        "{\"format\": \"rustqual SCIP stamp\", \"version\": 3, \"index\": \"0000000000000000-1\", \"base\": \"\", \"documents\": {\"a\": \"0000000000000000-1\", \"a\": \"0000000000000000-1\"}, \"settings\": {}}",
        "{\"format\": \"rustqual SCIP stamp\", \"version\": 3, \"index\": \"0000000000000000-1\", \"base\": \"\", \"documents\": {\"a\": \"nothing\"}, \"settings\": {}}",
        "{\"format\": \"rustqual SCIP stamp\", \"version\": 3, \"index\": \"0000000000000000-1\", \"base\": \"\", \"documents\": {}, \"settings\": {}, \"extra\": 1}",
    ] {
        let (_dir, here, path) = project();
        std::fs::write(stamp_of(&path), text).expect("write");
        let said = stamp(&path, &here).expect_err(text);
        assert!(said.contains("delete"), "{text}: {said}");
        assert_eq!(
            std::fs::read_to_string(stamp_of(&path)).expect("kept"),
            text
        );
        let why = refused(&path, &here);
        assert_eq!(why.len(), 1, "{text}: {why:?}");
        assert!(outdated(&path, &here).is_empty(), "{text}");
    }
}

#[test]
fn a_file_in_no_stamps_form_is_named_before_anything_cargo_says() {
    let (_dir, here, path) = project();
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    std::fs::write(stamp_of(&path), "notes").expect("write");
    let said = stamp(&path, &here).expect_err("refused");
    assert!(said.contains("delete"), "{said}");
}

#[test]
fn a_stamp_of_an_earlier_version_is_no_stamp_of_this_one() {
    // A stamp of version 2 that fit the index once; the code changed since,
    // and the index was copied back, newer than the code.
    let (_dir, here, path) = project();
    let old = "rustqual SCIP stamp 2\nindex 0000000000000000-1\n0000000000000000-1 src/lib.rs\n";
    std::fs::write(stamp_of(&path), old).expect("write");
    std::fs::write(here.join("src/lib.rs"), "pub fn g() {}").expect("write");
    later(Path::new(&path), 5);
    assert_eq!(refused(&path, &here).len(), 1);
    assert!(stamp(&path, &here).is_err());
    assert_eq!(std::fs::read_to_string(stamp_of(&path)).expect("kept"), old);
}

#[test]
fn a_stamp_of_another_index_keeps_the_index_from_use_until_it_is_stamped_again() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    // Written again, or copied from a cache: its time says nothing.
    index_of(&here, &path, &["src/lib.rs", "src/x.rs"]);
    let why = refused(&path, &here);
    assert!(why.len() == 1 && why[0].contains("stamp"), "{why:?}");
    assert_eq!(stamp(&path, &here), Ok(vec![stamp_of(&path)]));
    assert!(refused(&path, &here).is_empty());
}

#[test]
fn a_name_is_stamped_as_it_is() {
    let (_dir, here, path) = project();
    let odd = "src/more\nnotes.rs";
    std::fs::write(here.join(odd), "").expect("write");
    later(&here.join(odd), 0);
    index_of(&here, &path, &["src/lib.rs", odd]);
    stamp(&path, &here).expect("stamped");
    assert_eq!(stamp(&path, &here), Ok(vec![stamp_of(&path)]));
    std::fs::write(here.join(odd), "pub fn g() {}").expect("write");
    assert_eq!(outdated(&path, &here), [odd]);
}

/// Stamp an index of the project at `here` that lists `document` beside
/// `src/lib.rs`, then change the document: it is named.
fn a_changed_document_is_named(here: &Path, path: &str, document: &str) {
    let file = here.join(document);
    std::fs::create_dir_all(file.parent().expect("a folder")).expect("a directory");
    std::fs::write(&file, "pub fn d() {}").expect("write");
    later(&file, 0);
    index_of(here, path, &["src/lib.rs", document]);
    stamp(path, here).expect("stamped");
    std::fs::write(&file, "pub fn e() {}").expect("write");
    assert_eq!(outdated(path, here), [document]);
}

#[cfg(unix)]
#[test]
fn a_backslash_is_part_of_a_name_on_unix() {
    // `src\driver.rs` is a file of the project's folder, not `src/driver.rs`.
    let (_dir, here, path) = project();
    let (slashed, backslashed) = ("src/driver.rs", "src\\driver.rs");
    for name in [slashed, backslashed] {
        std::fs::write(here.join(name), "pub fn d() {}").expect("write");
        later(&here.join(name), 0);
    }
    index_of(&here, &path, &["src/lib.rs", slashed, backslashed]);
    stamp(&path, &here).expect("stamped");
    std::fs::write(here.join(backslashed), "pub fn e() {}").expect("write");
    assert_eq!(outdated(&path, &here), [backslashed]);
    std::fs::write(here.join(slashed), "pub fn e() {}").expect("write");
    let mut both = outdated(&path, &here);
    both.sort();
    assert_eq!(both, [slashed, backslashed]);
}

#[test]
fn every_document_of_the_index_is_stamped_hidden_or_not() {
    let (_dir, here, path) = project();
    a_changed_document_is_named(&here, &path, ".impl/driver.rs");
}

#[cfg(unix)]
#[test]
fn what_a_link_points_to_is_stamped() {
    for (name, target) in [
        ("src/driver.rs", "actual.txt"),
        ("Cargo.toml", "pkg.toml"),
        (".cargo/config.toml", "opts.toml"),
    ] {
        let (_dir, here, path) = project();
        let link = here.join(name);
        std::fs::create_dir_all(link.parent().expect("a folder")).expect("a directory");
        let real = here.join(target);
        match name {
            "Cargo.toml" => std::fs::rename(&link, &real).expect("move"),
            _ => std::fs::write(&real, "").expect("write"),
        }
        std::os::unix::fs::symlink(&real, &link).expect("a link");
        later(&real, 0);
        index_of(&here, &path, &["src/lib.rs", "src/driver.rs"]);
        stamp(&path, &here).unwrap_or_else(|e| panic!("{name}: {e}"));
        let text = std::fs::read_to_string(&real).expect("read");
        std::fs::write(&real, format!("{text}\n# changed\n")).expect("write");
        assert_eq!(outdated(&path, &here), [name], "{name}");
    }
}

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

const WORKSPACES: [&str; 3] = [
    "[workspace]\nmembers = [\"first\", \"second\"]\n",
    "[ workspace ]\nmembers = [\"first\", \"second\"]\n",
    "workspace.members = [\"first\", \"second\"]\n",
];

#[test]
fn a_stamp_covers_every_package_however_the_workspace_is_written() {
    for manifest in WORKSPACES {
        let (_dir, here, path) = project();
        std::fs::remove_file(here.join("src/lib.rs")).expect("remove");
        two_members(&here, manifest);
        // Made in the member, as `rust-analyzer scip first` does.
        let first = here.join("first");
        index_of(&first, &path, &["src/lib.rs"]);
        stamp(&path, &first).unwrap_or_else(|e| panic!("{manifest}: {e}"));
        let second = here.join("second/Cargo.toml");
        let text = std::fs::read_to_string(&second).expect("read");
        std::fs::write(&second, format!("{text}[features]\ndefault = []\n")).expect("write");
        let found = outdated(&path, &first);
        assert!(
            found.len() == 1 && found[0].ends_with("second/Cargo.toml"),
            "{manifest}: {found:?}"
        );
    }
}

#[test]
fn without_a_stamp_every_package_counts_however_the_workspace_is_written() {
    for manifest in WORKSPACES {
        let (_dir, here, path) = project();
        std::fs::remove_file(here.join("src/lib.rs")).expect("remove");
        two_members(&here, manifest);
        // Made in the member, as `rust-analyzer scip first` does.
        let first = here.join("first");
        index_of(&first, &path, &["src/lib.rs"]);
        assert!(outdated(&path, &first).is_empty(), "{manifest}");
        later(&here.join("second/Cargo.toml"), 3);
        let found = outdated(&path, &first);
        assert!(
            found.len() == 1 && found[0].ends_with("second/Cargo.toml"),
            "{manifest}: {found:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_pipe_for_a_manifest_blocks_nothing() {
    let (_dir, here, path) = project();
    std::fs::remove_file(here.join("Cargo.toml")).expect("remove");
    let status = std::process::Command::new("mkfifo")
        .arg(here.join("Cargo.toml"))
        .status();
    assert!(status.expect("mkfifo").success());
    let (sender, receiver) = std::sync::mpsc::channel();
    let (read_at, root) = (path.clone(), here.clone());
    std::thread::spawn(move || {
        let read = outdated(&read_at, &root);
        let stamped = stamp(&read_at, &root);
        drop(sender.send((read, stamped)));
    });
    let waited = receiver.recv_timeout(std::time::Duration::from_secs(20));
    let (_, stamped) = waited.expect("done without waiting for a writer");
    assert!(stamped.is_err(), "{stamped:?}");
}

#[test]
fn a_local_package_outside_the_workspace_cannot_be_stamped() {
    let (_dir, here, path) = project();
    // `Cargo.lock` lists a package of no registry that cargo does not know
    // as one of the workspace: a `path` dependency beside it.
    lock(&here, &["here", "beside"]);
    let said = stamp(&path, &here).expect_err("refused");
    assert!(said.contains("beside"), "{said}");
    assert!(!Path::new(&stamp_of(&path)).exists());
}

#[test]
fn an_index_without_a_lock_file_cannot_be_stamped() {
    let (_dir, here, path) = project();
    std::fs::remove_file(here.join("Cargo.lock")).expect("remove");
    let said = stamp(&path, &here).expect_err("refused");
    assert!(said.contains("Cargo.lock"), "{said}");
}

/// A crate at `dir/work` and, left out of its workspace, a package `sub` in
/// it, both with a `src/lib.rs`; an index of the crate alone.
fn crate_with_an_excluded_package(dir: &Path) -> (std::path::PathBuf, String) {
    let work = dir.join("work");
    for folder in [work.clone(), work.join("sub")] {
        std::fs::create_dir_all(folder.join("src")).expect("a directory");
        std::fs::write(folder.join("src/lib.rs"), "pub fn act() {}").expect("write");
        later(&folder.join("src/lib.rs"), 0);
    }
    package(&work, "top");
    let manifest = std::fs::read_to_string(work.join("Cargo.toml")).expect("read");
    let manifest = format!("{manifest}[workspace]\nexclude = [\"sub\"]\n");
    std::fs::write(work.join("Cargo.toml"), manifest).expect("write");
    later(&work.join("Cargo.toml"), 0);
    package(&work.join("sub"), "sub");
    let path = work.join("index.scip").display().to_string();
    index_of(&work, &path, &["src/lib.rs"]);
    (work, path)
}

/// Whether the index is used for the file of `sub`: it is not where it is
/// taken for an index of other code.
fn speaks_for_the_file_of_sub(path: &str, dir: &Path) -> bool {
    let sub = dir.join("moved/sub");
    let read = ScipIndex::read(&[path.to_string()], &sub, &collect_rust_files(&sub));
    let read = read.expect("an index");
    read.foreign.is_empty() && read.places("src/lib.rs").is_some()
}

#[test]
fn a_moved_index_is_not_taken_for_a_package_in_its_project() {
    for stamped in [false, true] {
        let dir = tempfile::Builder::new()
            .prefix("scip_")
            .tempdir()
            .expect("a directory");
        let (work, _) = crate_with_an_excluded_package(dir.path());
        if stamped {
            let path = work.join("index.scip").display().to_string();
            stamp(&path, &work).expect("stamped");
        }
        std::fs::rename(&work, dir.path().join("moved")).expect("move");
        let path = dir.path().join("moved/index.scip").display().to_string();
        assert!(!speaks_for_the_file_of_sub(&path, dir.path()), "{stamped}");
    }
}

#[test]
fn a_stamp_finds_a_moved_project_where_its_index_is() {
    let dir = tempfile::Builder::new()
        .prefix("scip_")
        .tempdir()
        .expect("a directory");
    let (work, path) = crate_with_an_excluded_package(dir.path());
    stamp(&path, &work).expect("stamped");
    std::fs::rename(&work, dir.path().join("moved")).expect("move");
    let moved = dir.path().join("moved");
    let path = moved.join("index.scip").display().to_string();
    let read = ScipIndex::read(
        std::slice::from_ref(&path),
        &moved,
        &collect_rust_files(&moved),
    );
    let read = read.expect("an index");
    assert!(read.places("src/lib.rs").is_some());
    assert!(read.foreign.is_empty() && read.refused.is_empty() && read.outdated.is_empty());
}

#[test]
fn a_stamp_cargo_cannot_check_keeps_the_index_from_use() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    assert!(refused(&path, &here).is_empty());
    std::fs::remove_file(here.join("Cargo.lock")).expect("remove");
    let why = refused(&path, &here);
    assert!(why.len() == 1 && why[0].contains("Cargo.lock"), "{why:?}");
}
