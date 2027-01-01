use super::scip_bytes::{address, bytes, document, index, number, occurrence};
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
    assert!(found.places("other.rs").is_none());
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
fn a_backslash_separates_the_parts_of_a_name_on_windows_only() {
    let places = [occurrence(&[0, 3, 7], WORK, true)];
    let found = decoded(&index("", &[document(r"src\a\mod.rs", &places)]));
    // On Unix it is a character of the name: `src\a\mod.rs` is a file of
    // the project's folder.
    let name = match cfg!(windows) {
        true => "src/a/mod.rs",
        false => r"src\a\mod.rs",
    };
    assert!(found.places(name).is_some());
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
    let missing = ScipIndex::read(
        &["/nowhere/index.scip".to_string()],
        Path::new("."),
        &[],
        None,
    );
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
