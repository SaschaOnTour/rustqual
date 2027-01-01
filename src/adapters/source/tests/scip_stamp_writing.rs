//! Writing a stamp: it may only say what reading it would say, and it may
//! destroy nothing.

use super::scip_bytes::{address, document, index};
use super::scip_stamp::{later, outdated, project, stamp};
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip_inputs;
use std::path::Path;

/// Where the stamp of the index at `path` is written.
fn stamp_of(path: &str) -> String {
    format!("{path}.stamp")
}

#[test]
fn an_index_its_stamp_calls_outdated_is_not_stamped_again() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    let stamped = std::fs::read_to_string(stamp_of(&path)).expect("a stamp");
    // The code changes; the index is copied back, newer than the code.
    std::fs::write(here.join("src/lib.rs"), "pub fn g() {}").expect("write");
    later(Path::new(&path), 10);
    let refused = stamp(&path, &here).expect_err("refused");
    assert!(refused.contains("src/lib.rs"), "{refused}");
    let kept = std::fs::read_to_string(stamp_of(&path)).expect("a stamp");
    assert_eq!(kept, stamped);
    assert_eq!(outdated(&path, &here), ["src/lib.rs"]);
}

#[test]
fn a_fitting_stamp_is_written_again_whatever_the_times() {
    let (_dir, here, path) = project();
    stamp(&path, &here).expect("stamped");
    later(&here.join("src/lib.rs"), 5);
    assert_eq!(stamp(&path, &here), Ok(vec![stamp_of(&path)]));
}

#[test]
fn a_stamp_written_for_the_project_fits_an_analysis_of_a_part() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("Cargo.toml"), "[package]").expect("write");
    std::fs::write(here.join("Cargo.lock"), "").expect("write");
    later(&here.join("Cargo.toml"), 0);
    later(&here.join("Cargo.lock"), 0);
    stamp(&path, &here).expect("stamped");
    later(&here.join("src/lib.rs"), 5);
    assert!(outdated(&path, &here.join("src")).is_empty());
    std::fs::write(here.join("src/lib.rs"), "pub fn g() {}").expect("write");
    // Named as the analysis names it.
    assert_eq!(outdated(&path, &here.join("src")), ["lib.rs"]);
}

#[test]
fn an_index_that_knows_none_of_the_analysed_files_is_not_stamped() {
    let (_dir, here, path) = project();
    let other = here.join("unrelated");
    std::fs::create_dir_all(other.join("src")).expect("a directory");
    std::fs::write(other.join("src/lib.rs"), "pub fn h() {}").expect("write");
    later(&other.join("src/lib.rs"), 0);
    later(Path::new(&path), 5);
    let refused = stamp(&path, &other).expect_err("refused");
    assert!(refused.contains("other code"), "{refused}");
    assert!(!Path::new(&stamp_of(&path)).exists());
}

#[test]
fn a_stamp_overwrites_no_index_and_no_file_that_is_no_stamp() {
    let (_dir, here, path) = project();
    let bytes = index(&address(&here), &[document("src/lib.rs", &[])]);
    let second = stamp_of(&path);
    std::fs::write(&second, &bytes).expect("write");
    later(Path::new(&second), 1);
    let both = [path.clone(), second.clone()];
    let refused = scip_inputs::stamp(&both, &here, &collect_rust_files(&here));
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(std::fs::read(&second).expect("kept"), bytes);
    std::fs::write(&second, "notes").expect("write");
    let refused = stamp(&path, &here).expect_err("refused");
    assert!(refused.contains("no stamp"), "{refused}");
    assert_eq!(std::fs::read_to_string(&second).expect("kept"), "notes");
}

#[test]
fn no_stamp_is_written_where_one_index_is_refused() {
    let (_dir, here, path) = project();
    let other = here.join("other.scip");
    let bytes = index(&address(&here), &[document("src/lib.rs", &[])]);
    std::fs::write(&other, bytes).expect("write");
    // The first index is newer than the code, the second older.
    later(&other, 1);
    later(&here.join("src/lib.rs"), 3);
    later(Path::new(&path), 6);
    let other = other.display().to_string();
    let both = [path.clone(), other];
    let refused = scip_inputs::stamp(&both, &here, &collect_rust_files(&here));
    assert!(refused.is_err(), "{refused:?}");
    assert!(!Path::new(&stamp_of(&path)).exists());
}

#[test]
fn a_stamp_names_each_file_once_however_the_root_is_spelled() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("Cargo.toml"), "[package]").expect("write");
    later(&here.join("Cargo.toml"), 0);
    let spelled = here.join("src/..");
    stamp(&path, &spelled).expect("stamped");
    let text = std::fs::read_to_string(stamp_of(&path)).expect("a stamp");
    let lines: Vec<&str> = text.lines().filter(|l| l.ends_with("src/lib.rs")).collect();
    assert_eq!(lines.len(), 1, "{text}");
    later(&here.join("src/lib.rs"), 5);
    assert!(outdated(&path, &here).is_empty());
    assert!(outdated(&path, &here.join("src")).is_empty());
    assert_eq!(stamp(&path, &here), Ok(vec![stamp_of(&path)]));
}

#[test]
fn a_file_outside_the_part_analysed_keeps_the_stamp_it_had() {
    let (_dir, here, path) = project();
    std::fs::write(here.join("build.rs"), "fn main() {}").expect("write");
    later(&here.join("build.rs"), 0);
    stamp(&path, &here).expect("stamped");
    later(&here.join("build.rs"), 5);
    assert!(outdated(&path, &here.join("src")).is_empty());
    assert_eq!(stamp(&path, &here.join("src")), Ok(vec![stamp_of(&path)]));
    std::fs::write(here.join("build.rs"), "fn main() { let _ = 1; }").expect("write");
    let found = outdated(&path, &here.join("src"));
    assert!(
        found.len() == 1 && found[0].ends_with("/build.rs"),
        "{found:?}"
    );
}
