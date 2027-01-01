//! Whether an index belongs to the code, and is not older than it.

use super::scip_bytes::{address, document, index};
use crate::adapters::source::filesystem::collect_rust_files;
use crate::adapters::source::scip::ScipIndex;
use std::path::Path;

fn read(paths: &[String], root: &Path) -> Result<ScipIndex, String> {
    ScipIndex::read(paths, root, &collect_rust_files(root), None)
}

/// Two projects beside each other, each with an index that knows its file.
fn projects() -> (tempfile::TempDir, impl Fn(&str, &str) -> String) {
    let dir = tempfile::Builder::new()
        .prefix("scip_")
        .tempdir()
        .expect("a directory");
    for project in ["here", "there"] {
        let src = dir.path().join(project).join("src");
        std::fs::create_dir_all(&src).expect("a directory");
        std::fs::write(src.join("lib.rs"), "").expect("write");
    }
    let root = dir.path().to_path_buf();
    let write = move |project: &str, file: &str| {
        let address = address(&root.join(project));
        let path = root.join(format!("{project}.scip"));
        std::fs::write(&path, index(&address, &[document(file, &[])])).expect("write");
        path.display().to_string()
    };
    (dir, write)
}

#[test]
fn an_index_of_other_code_is_named() {
    let (dir, write) = projects();
    let here = dir.path().join("here");
    let foreign = |paths: &[String]| read(paths, &here).expect("an index").foreign;
    let own = write("here", "src/lib.rs");
    assert!(foreign(std::slice::from_ref(&own)).is_empty());
    // Made in another directory, though its files have the same names.
    let other = write("there", "src/lib.rs");
    assert_eq!(foreign(&[own.clone(), other.clone()]), [other]);
    // Knows no file that is here.
    let empty = write("gone", "src/main.rs");
    assert_eq!(foreign(&[own.clone(), empty.clone()]), [empty]);
    let gone = write("gone", "src/lib.rs");
    assert!(foreign(&[gone]).is_empty());
}

#[test]
fn an_index_fits_though_one_of_its_files_is_gone() {
    let (dir, write) = projects();
    let path = write("here", "src/lib.rs");
    let address = address(&dir.path().join("here"));
    let files = ["src/lib.rs", "target/out.rs"].map(|file| document(file, &[]));
    std::fs::write(&path, index(&address, &files)).expect("write");
    let found = read(&[path], &dir.path().join("here")).expect("an index");
    assert!(found.foreign.is_empty());
}

#[test]
fn the_manifest_of_a_member_and_the_settings_of_cargo_count_as_well() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::create_dir(dir.path().join("here/.cargo")).expect("a directory");
    for name in ["src/Cargo.toml", ".cargo/config.toml"] {
        let path = dir.path().join("here").join(name);
        let file = std::fs::File::create(&path).expect("create");
        file.set_modified(later).expect("set the time");
        let found = read(std::slice::from_ref(&own), &dir.path().join("here"));
        assert_eq!(found.expect("an index").outdated, [name]);
        std::fs::remove_file(path).expect("remove");
    }
}

#[test]
fn a_file_outside_of_what_is_analysed_may_have_changed() {
    let (dir, write) = projects();
    let project = dir.path().join("here");
    let path = write("here", "src/lib.rs");
    let files = ["src/lib.rs", "other.rs", "target/out.rs"];
    let documents = files.map(|file| document(file, &[]));
    std::fs::write(&path, index(&address(&project), &documents)).expect("write");
    std::fs::create_dir_all(project.join("target")).expect("a directory");
    // There when the index was made: a document gone since outdates it.
    let old = std::fs::File::create(project.join("other.rs")).expect("create");
    old.set_modified(std::time::UNIX_EPOCH)
        .expect("set the time");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let change = |file: &str| {
        let file = std::fs::File::create(project.join(file)).expect("create");
        file.set_modified(later).expect("set the time");
    };
    let outdated = |root: &str| {
        let found = read(std::slice::from_ref(&path), &project.join(root));
        found.expect("an index").outdated.len()
    };
    // Written by a build, not by hand.
    change("target/out.rs");
    assert_eq!((outdated(""), outdated("src/lib.rs")), (0, 0));
    change("other.rs");
    assert_eq!(
        (outdated(""), outdated("src"), outdated("src/lib.rs")),
        (1, 1, 1)
    );
}

#[test]
fn one_file_alone_needs_an_index_of_its_project() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let other = write("there", "src/lib.rs");
    let file = dir.path().join("here/src/lib.rs");
    let found = read(&[own, other.clone()], &file).expect("an index");
    assert_eq!(found.foreign, [other]);
}

#[test]
fn a_part_of_a_moved_project_fits_its_index() {
    // Made where the project was before (a cache, another checkout): its
    // folder is found again where most of its files are.
    let (dir, write) = projects();
    let moved = write("gone", "src/lib.rs");
    for (part, name) in [("here", "src/lib.rs"), ("here/src", "lib.rs")] {
        let found = read(std::slice::from_ref(&moved), &dir.path().join(part));
        let found = found.expect("an index");
        assert!(found.foreign.is_empty(), "{part}");
        assert!(found.places(name).is_some(), "{part}");
    }
    let file = dir.path().join("here/src/lib.rs");
    let found = read(std::slice::from_ref(&moved), &file).expect("an index");
    assert!(found.foreign.is_empty());
    assert_eq!(found.files().count(), 1);
}

#[test]
fn one_file_alone_is_found_in_the_index() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let file = dir.path().join("here/src/lib.rs");
    let found = read(&[own], &file).expect("an index");
    // By the name the analysis gives it: the path as given.
    let name = crate::adapters::source::filesystem::display_path(&file, &file);
    assert!(found.places(&name).is_some(), "{name}");
    assert!(found.places("").is_none());
    assert!(found.foreign.is_empty());
    // A file in no module is one of this project, too.
    let other = dir.path().join("here/src/loose.rs");
    std::fs::write(&other, "").expect("write");
    let own = write("here", "src/lib.rs");
    let found = read(&[own], &other).expect("an index");
    assert!(found.foreign.is_empty());
}

#[test]
fn a_manifest_newer_than_the_index_counts_as_changed_code() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let manifest = dir.path().join("here/Cargo.toml");
    let file = std::fs::File::create(&manifest).expect("create");
    let outdated = |root: &str| {
        let root = dir.path().join(root);
        read(std::slice::from_ref(&own), &root)
            .expect("an index")
            .outdated
    };
    file.set_modified(std::time::UNIX_EPOCH)
        .expect("set the time");
    assert!(outdated("here").is_empty());
    file.set_modified(later).expect("set the time");
    assert_eq!(outdated("here"), ["Cargo.toml"]);
    // It lies above what is analysed.
    assert_eq!(outdated("here/src").len(), 1);
    // One above the workspace changes nothing, nor one above the package.
    let above = dir.path().join("Cargo.toml");
    std::fs::rename(&manifest, &above).expect("move");
    for own in ["[workspace]", "[package]"] {
        std::fs::write(&manifest, own).expect("write");
        let file = std::fs::File::open(&manifest).expect("open");
        file.set_modified(std::time::UNIX_EPOCH)
            .expect("set the time");
        assert!(outdated("here").is_empty() && outdated("here/src").is_empty());
    }
    // A workspace above the package: the index made in it is of a part, and
    // not used whatever the times say.
    std::fs::write(&above, "[workspace]\nmembers = [\"here\"]").expect("write");
    let found = read(std::slice::from_ref(&own), &dir.path().join("here"));
    let refused = found.expect("an index").refused;
    assert!(
        refused.len() == 1 && refused[0].contains("a part of the workspace"),
        "{refused:?}"
    );
}

#[test]
fn files_newer_than_the_index_are_named() {
    let dir = tempfile::Builder::new()
        .prefix("scip_")
        .tempdir()
        .expect("a directory");
    let write = |name: &str, age: u64, content: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, content).expect("write");
        let time = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
        let file = std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_modified(time).expect("set the time");
        path
    };
    let early = write("early.scip", 20, &index("", &[]));
    write("old.rs", 30, b"");
    let outdated = |paths: &[&std::path::PathBuf]| {
        let paths: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
        let read = read(&paths, dir.path());
        read.expect("an index").outdated
    };
    assert!(outdated(&[&early]).is_empty());
    write("new.rs", 10, b"");
    assert_eq!(outdated(&[&early]), ["new.rs"]);
    // One of several that is older than the file is enough.
    let late = write("late.scip", 5, &index("", &[]));
    assert!(outdated(&[&late]).is_empty());
    assert_eq!(outdated(&[&late, &early]), ["new.rs"]);
}

/// A lone file that changed arrives twice, as analysed and from the index,
/// and is named once, by the name the analysis gives it. The `./` makes the
/// two spellings differ, as a relative path given on the command line does.
#[test]
fn a_changed_file_analysed_alone_is_named_once() {
    let (dir, write) = projects();
    let path = write("here", "src/lib.rs");
    let file = dir.path().join("here/./src/lib.rs");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    let handle = std::fs::File::options()
        .write(true)
        .open(&file)
        .expect("open");
    handle.set_modified(later).expect("set the time");
    let found = read(std::slice::from_ref(&path), &file).expect("an index");
    let name = crate::adapters::source::filesystem::display_path(&file, &file);
    assert_eq!(found.outdated, [name]);
}
