//! What a stamp covers and what stands where it is written: it covers the
//! whole workspace of its index, it replaces only a stamp, and it destroys
//! no other file, whatever its name.

use super::scip_bytes::{address, document, index};
use super::scip_stamp::{index_again, later, outdated, project, stamp};
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip_inputs;
use std::path::Path;

fn stamp_of(path: &str) -> String {
    format!("{path}.stamp")
}

#[test]
fn a_stamp_destroys_no_file_beside_it_whatever_its_name() {
    let (_dir, here, path) = project();
    let bytes = std::fs::read(&path).expect("the index");
    // Another index named as the stamp's file once was, and a file named as
    // the one it is written to first.
    let second = format!("{path}.stamp.new");
    std::fs::write(&second, &bytes).expect("write");
    later(Path::new(&second), 1);
    let first = format!("{path}.stamp.{}.0.tmp", std::process::id());
    std::fs::write(&first, "keep").expect("write");
    let both = [path.clone(), second.clone()];
    let written = scip_inputs::stamp(&both, &here, &collect_rust_files(&here));
    assert_eq!(written, Ok(vec![stamp_of(&path), stamp_of(&second)]));
    assert_eq!(std::fs::read(&second).expect("kept"), bytes);
    assert_eq!(std::fs::read_to_string(&first).expect("kept"), "keep");
    assert_eq!(std::fs::read(&path).expect("kept"), bytes);
}

#[test]
fn where_one_stamp_cannot_be_written_none_is() {
    let (_dir, here, path) = project();
    let locked = here.join("locked");
    std::fs::create_dir(&locked).expect("a directory");
    let second = locked.join("index.scip");
    std::fs::copy(&path, &second).expect("copy");
    later(&second, 1);
    let mut read_only = std::fs::metadata(&locked).expect("meta").permissions();
    read_only.set_readonly(true);
    std::fs::set_permissions(&locked, read_only.clone()).expect("read only");
    // Whoever may write anyway (root) cannot see the case.
    if std::fs::write(locked.join("probe"), "").is_ok() {
        return;
    }
    let both = [path.clone(), second.display().to_string()];
    let refused = scip_inputs::stamp(&both, &here, &collect_rust_files(&here));
    #[allow(clippy::permissions_set_readonly_false)]
    read_only.set_readonly(false);
    std::fs::set_permissions(&locked, read_only).expect("writable");
    assert!(refused.is_err(), "{refused:?}");
    assert!(!Path::new(&stamp_of(&path)).exists());
    let left: Vec<_> = std::fs::read_dir(&here).expect("list").flatten().collect();
    assert!(
        left.iter()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")),
        "{left:?}"
    );
}

#[cfg(unix)]
#[test]
fn only_a_plain_file_in_a_stamps_form_is_a_stamp() {
    let (_dir, here, path) = project();
    let target = stamp_of(&path);
    let refused = |what: &str| {
        let refused = stamp(&path, &here).expect_err(what);
        assert!(refused.contains("no stamp"), "{what}: {refused}");
    };
    std::os::unix::fs::symlink("absent", &target).expect("a link");
    refused("a link to nothing");
    assert!(std::fs::symlink_metadata(&target)
        .expect("kept")
        .is_symlink());
    std::fs::remove_file(&target).expect("remove");
    let status = std::process::Command::new("mkfifo").arg(&target).status();
    assert!(status.expect("mkfifo").success());
    // Read, a pipe without a writer would block the run.
    refused("a pipe");
    assert!(outdated(&path, &here).is_empty());
    std::fs::remove_file(&target).expect("remove");
    let text = "rustqual SCIP stamp 2\nhello, no actual stamp\n";
    std::fs::write(&target, text).expect("write");
    refused("the header alone");
    assert_eq!(std::fs::read_to_string(&target).expect("kept"), text);
    // A stamp of an earlier version is written over.
    std::fs::write(&target, "rustqual SCIP stamp 1\nindex 0-0\n").expect("write");
    assert_eq!(stamp(&path, &here), Ok(vec![target.clone()]));
    // A link to a real stamp is a link.
    let real = here.join("real.stamp");
    std::fs::rename(&target, &real).expect("move");
    std::os::unix::fs::symlink(&real, &target).expect("a link");
    refused("a link to a stamp");
    assert!(std::fs::symlink_metadata(&target)
        .expect("kept")
        .is_symlink());
}

#[test]
fn an_index_is_stamped_only_if_it_knows_an_analysed_file() {
    let (_dir, here, path) = project();
    let apart = here.join("apart");
    std::fs::create_dir_all(apart.join("src")).expect("a directory");
    std::fs::write(apart.join("src/lib.rs"), "pub fn h() {}").expect("write");
    let own = apart.join("index.scip");
    let bytes = index(&address(&apart), &[document("src/lib.rs", &[])]);
    std::fs::write(&own, bytes).expect("write");
    later(&apart.join("src/lib.rs"), 0);
    later(&own, 1);
    later(Path::new(&path), 1);
    let both = [own.display().to_string(), path.clone()];
    let refused = scip_inputs::stamp(&both, &apart, &collect_rust_files(&apart));
    assert!(refused.is_err(), "{refused:?}");
    assert!(!Path::new(&stamp_of(&both[0])).exists());
}

/// A workspace of two packages, `first` and `second`, at `here`.
fn two_members(here: &Path) {
    std::fs::write(
        here.join("Cargo.toml"),
        "[workspace]\nmembers = [\"first\", \"second\"]\n",
    )
    .expect("write");
    for member in ["first", "second"] {
        std::fs::create_dir_all(here.join(member).join("src")).expect("a directory");
        std::fs::write(here.join(member).join("Cargo.toml"), "[package]\n").expect("write");
        std::fs::write(here.join(member).join("src/lib.rs"), "").expect("write");
        later(&here.join(member).join("Cargo.toml"), 0);
        later(&here.join(member).join("src/lib.rs"), 0);
    }
    later(&here.join("Cargo.toml"), 0);
}

#[test]
fn a_stamp_covers_the_settings_of_every_package_of_the_workspace() {
    let (_dir, here, path) = project();
    two_members(&here);
    later(Path::new(&path), 1);
    // Stamped for one member first; a feature of the other changes.
    let first = here.join("first");
    let bytes = index(&address(&here), &[document("first/src/lib.rs", &[])]);
    std::fs::write(&path, bytes).expect("write");
    later(Path::new(&path), 1);
    stamp(&path, &first).expect("stamped");
    std::fs::write(
        here.join("second/Cargo.toml"),
        "[package]\n[features]\ndefault = []\n",
    )
    .expect("write");
    let found = outdated(&path, &first);
    assert!(
        found.len() == 1 && found[0].ends_with("second/Cargo.toml"),
        "{found:?}"
    );
}

#[test]
fn a_stamp_names_what_the_project_holds_now_not_what_it_held() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("src/extra.rs"), "pub fn ok() {}").expect("write");
    later(&here.join("src/extra.rs"), 0);
    stamp(&path, &here).expect("stamped");
    std::fs::remove_file(here.join("src/extra.rs")).expect("remove");
    let text = |path: &str| std::fs::read_to_string(stamp_of(path)).expect("a stamp");
    assert_eq!(outdated(&path, &here), ["src/extra.rs"]);
    // Made again after the file went: another index, stamped over the old
    // stamp.
    index_again(&here, &path, "src/gone.rs", 3);
    stamp(&path, &here).expect("stamped");
    assert!(!text(&path).contains("extra.rs"), "{}", text(&path));
}

#[test]
fn a_stamp_that_cannot_be_moved_in_place_says_which_were_written_and_leaves_nothing() {
    let dir = tempfile::Builder::new()
        .prefix("test_")
        .tempdir()
        .expect("dir");
    let first = dir
        .path()
        .join("first.stamp")
        .to_string_lossy()
        .into_owned();
    // A directory stands where the second goes: it takes no file over it.
    let second = dir.path().join("second.stamp");
    std::fs::create_dir_all(second.join("inside")).expect("a directory");
    let second = second.to_string_lossy().into_owned();
    let stamps = [
        (first.clone(), "a".to_string()),
        (second.clone(), "b".to_string()),
    ];
    let said = crate::adapters::source::scip_stamp::publish(&stamps).expect_err("refused");
    assert!(
        said.contains(&second) && said.ends_with(&format!("written before: {first}")),
        "{said}"
    );
    assert_eq!(std::fs::read_to_string(&first).expect("written"), "a");
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .expect("list")
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
}

#[test]
fn without_a_stamp_the_settings_of_every_package_of_the_workspace_count_too() {
    let (_dir, here, path) = project();
    two_members(&here);
    let bytes = index(&address(&here), &[document("first/src/lib.rs", &[])]);
    std::fs::write(&path, bytes).expect("write");
    later(Path::new(&path), 1);
    let first = here.join("first");
    assert_eq!(outdated(&path, &first), Vec::<String>::new());
    later(&here.join("second/Cargo.toml"), 2);
    let found = outdated(&path, &first);
    assert!(
        found.len() == 1 && found[0].ends_with("second/Cargo.toml"),
        "{found:?}"
    );
}
