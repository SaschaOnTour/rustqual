use super::scip_bytes::{self, bytes, document, index, number, occurrence};
use crate::adapters::source::scip::{Reader, ScipIndex};
use std::path::Path;

const WORK: &str = "rust-analyzer cargo app 0.1.0 lib/work().";

fn decoded(index: &[u8]) -> ScipIndex {
    decoded_from(index, Path::new("/nowhere")).expect("an index")
}

fn decoded_from(index: &[u8], root: &Path) -> Result<ScipIndex, String> {
    let mut reader = Reader::default();
    reader.read(index, root).map(|_| reader.index)
}

#[test]
fn indexes_of_several_builds_add_up() {
    let build = |places: &[Vec<u8>]| index("", &[document("src/lib.rs", places)]);
    let other = "rust-analyzer cargo app 0.1.0 lib/other().";
    let both = occurrence(&[0, 3, 7], WORK, true);
    let mut reader = Reader::default();
    for places in [
        [both.clone(), occurrence(&[1, 0, 4], WORK, false)],
        [both, occurrence(&[1, 0, 4], other, false)],
    ] {
        reader
            .read(&build(&places), Path::new("."))
            .expect("an index");
    }
    let found = reader.index;
    let places = found.places("src/lib.rs").expect("the file").iter();
    let seen: Vec<_> = places
        .map(|p| (p.line, found.symbol(p.symbol.expect("a symbol"))))
        .collect();
    assert_eq!(seen, [(1, WORK), (2, WORK), (2, other)]);
}

#[test]
fn a_place_names_its_symbol_and_whether_it_is_declared_there() {
    let long_line = 300;
    let places = [
        occurrence(&[long_line, 130, 134], WORK, false),
        occurrence(&[0, 3, 7], WORK, true),
        occurrence(&[1, 8, 9], "local 4", true),
    ];
    let found = decoded(&index("file:///gone", &[document("src/lib.rs", &places)]));
    let places = found.places("src/lib.rs").expect("the file");
    let seen: Vec<_> = places
        .iter()
        .map(|p| {
            let name = p.symbol.map(|id| found.symbol(id));
            (p.line, p.start, p.end, name, p.defines)
        })
        .collect();
    let expected = [
        (1, 3, 7, Some(WORK), true),
        (2, 8, 9, None, true),
        (301, 130, 134, Some(WORK), false),
    ];
    assert_eq!(seen, expected);
    assert!(found.places("src/other.rs").is_none());
}

#[test]
fn a_symbol_is_the_same_in_every_file() {
    let file = |path| document(path, &[occurrence(&[0, 0, 4], WORK, false)]);
    let found = decoded(&index("", &[file("a.rs"), file("b.rs")]));
    let symbol = |path| found.places(path).expect("the file")[0].symbol;
    assert_eq!(symbol("a.rs"), symbol("b.rs"));
    assert_eq!(found.files().count(), 2);
}

#[test]
fn a_range_over_several_lines_is_no_name() {
    let module = occurrence(&[0, 0, 9, 0], "rust-analyzer cargo app 0.1.0 lib/", true);
    let found = decoded(&index("", &[document("src/lib.rs", &[module])]));
    assert_eq!(found.places("src/lib.rs"), Some(&[][..]));
}

#[test]
fn unknown_fields_are_stepped_over() {
    let others = [vec![11 << 3 | 1], vec![7; 8], vec![12 << 3 | 5], vec![7; 4]].concat();
    let mut file = document("src/lib.rs", &[occurrence(&[0, 0, 4], WORK, false)]);
    file.extend([number(9, 1), bytes(10, b"new"), others].concat());
    let mut whole = index("", &[file]);
    whole.extend(number(40, 2));
    assert_eq!(
        decoded(&whole).places("src/lib.rs").map(<[_]>::len),
        Some(1)
    );
}

#[test]
fn what_is_no_index_is_an_error() {
    let cut = index(
        "",
        &[document("a.rs", &[occurrence(&[0, 0, 4], WORK, false)])],
    );
    for (what, bytes) in [
        ("nothing", &b""[..]),
        ("text", b"TN:\nSF:src/lib.rs\n"),
        ("no metadata", &bytes(2, b"")),
        ("cut off", &cut[..cut.len() - 1]),
    ] {
        let error = decoded_from(bytes, Path::new("."));
        let error = error.expect_err(what);
        assert!(error.contains("rust-analyzer scip"), "{what}: {error}");
    }
    let missing = ScipIndex::read(&["/nowhere/index.scip".to_string()], Path::new("."));
    let missing = missing.expect_err("no file");
    assert!(missing.contains("/nowhere/index.scip"), "{missing}");
}

#[test]
fn files_are_named_as_seen_from_the_directory_under_analysis() {
    let project = tempfile::tempdir().expect("a directory");
    let inner = project.path().join("crates/a");
    std::fs::create_dir_all(&inner).expect("a directory");
    let names = |indexed: &Path, root: &Path| {
        let files = ["crates/a/src/lib.rs", "src/lib.rs"].map(|path| document(path, &[]));
        let bytes = index(&address(indexed), &files);
        let found = decoded_from(&bytes, root).expect("an index");
        let mut names: Vec<_> = found.files().map(|(name, _)| name.to_string()).collect();
        names.sort();
        names
    };
    let same = names(project.path(), project.path());
    assert_eq!(same, ["crates/a/src/lib.rs", "src/lib.rs"]);
    // What lies outside must not pass for a file inside.
    assert_eq!(
        names(project.path(), &inner),
        ["../src/lib.rs", "src/lib.rs"]
    );
    let above = names(&inner, project.path());
    assert_eq!(
        above,
        ["crates/a/crates/a/src/lib.rs", "crates/a/src/lib.rs"]
    );
}

#[test]
fn a_line_beyond_all_numbers_is_no_place() {
    let place = occurrence(&[u64::MAX, 0, 4], WORK, false);
    let found = decoded(&index("", &[document("a.rs", &[place])]));
    assert_eq!(found.places("a.rs").map(<[_]>::len), Some(0));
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
    let index = write("index.scip", 20, &index("", &[]));
    write("old.rs", 30, b"");
    let read = |paths: &[&std::path::PathBuf]| {
        let paths: Vec<_> = paths.iter().map(|p| p.display().to_string()).collect();
        let read = ScipIndex::read(&paths, dir.path());
        read.expect("an index").outdated
    };
    assert!(read(&[&index]).is_empty());
    write("new.rs", 10, b"");
    assert_eq!(read(&[&index]), ["new.rs"]);
    // One of several that is older than the file is enough.
    let late = write("late.scip", 5, &scip_bytes::index("", &[]));
    assert!(read(&[&late]).is_empty());
    assert_eq!(read(&[&late, &index]), ["new.rs"]);
}

#[test]
fn the_declaration_of_a_module_is_its_whole_file() {
    let module = "rust-analyzer cargo app 0.1.0 lib/spare/";
    let seen = |range: &[u64], symbol: &str, defines| {
        let places = [occurrence(range, symbol, defines)];
        let found = decoded(&index("", &[document("a.rs", &places)]));
        found.places("a.rs").map(<[_]>::len)
    };
    // A file without a line break at its end, and an empty one.
    assert_eq!(seen(&[0, 0, 17], module, true), Some(0));
    assert_eq!(seen(&[0, 0, 0], module, true), Some(0));
    // `mod spare {`, `spare::work()` and `work()`.
    assert_eq!(seen(&[0, 4, 9], module, true), Some(1));
    assert_eq!(seen(&[0, 0, 5], module, false), Some(1));
    assert_eq!(seen(&[0, 0, 4], WORK, true), Some(1));
}

#[test]
fn a_place_cut_off_is_none() {
    let cut = [bytes(1, &[0, 3, 7, 0x80]), bytes(2, WORK.as_bytes())].concat();
    let found = decoded(&index("", &[document("a.rs", &[cut])]));
    assert_eq!(found.places("a.rs").map(<[_]>::len), Some(0));
}

/// How an index names the directory it was made in.
fn address(dir: &Path) -> String {
    format!("file://{}", dir.display())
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
    let foreign = |paths: &[String]| ScipIndex::read(paths, &here).expect("an index").foreign;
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
    let found = ScipIndex::read(&[path], &dir.path().join("here")).expect("an index");
    assert!(found.foreign.is_empty());
}

#[test]
fn the_manifest_of_a_member_counts_as_well() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let manifest = dir.path().join("here/src/Cargo.toml");
    let file = std::fs::File::create(&manifest).expect("create");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    file.set_modified(later).expect("set the time");
    let found = ScipIndex::read(&[own], &dir.path().join("here")).expect("an index");
    assert_eq!(found.outdated, ["src/Cargo.toml"]);
}

#[test]
fn one_file_alone_is_found_in_the_index() {
    let (dir, write) = projects();
    let own = write("here", "src/lib.rs");
    let file = dir.path().join("here/src/lib.rs");
    let found = ScipIndex::read(&[own], &file).expect("an index");
    assert!(found.places("").is_some());
    assert!(found.foreign.is_empty());
    // A file in no module is one of this project, too.
    let own = write("here", "src/main.rs");
    let found = ScipIndex::read(&[own], &file).expect("an index");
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
        ScipIndex::read(std::slice::from_ref(&own), &root)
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
    std::fs::write(&above, "[workspace]").expect("write");
    let file = std::fs::File::options()
        .write(true)
        .open(&above)
        .expect("open");
    file.set_modified(later).expect("set the time");
    assert_eq!(outdated("here").len(), 1);
}
