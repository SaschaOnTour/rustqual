use crate::adapters::source::filesystem::*;

/// A fresh, non-hidden temp directory holding one file `subdir/file`.
fn tempdir_with_file(subdir: &str, file: &str, contents: &str) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("rustqual_test_")
        .tempdir()
        .unwrap();
    let sub = dir.path().join(subdir);
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join(file), contents).unwrap();
    dir
}

#[test]
fn test_collect_rust_files_dot_prefix_path() {
    // Simulates `./src/` — the "." component should not be filtered as hidden
    let dir = tempdir_with_file("src", "main.rs", "fn main() {}");

    // Access via ./src by using the parent with a "." prefix
    let dot_path = dir.path().join(".");
    let dot_src = dot_path.join("src");
    let files = collect_rust_files(&dot_src);
    assert!(
        !files.is_empty(),
        "collect_rust_files should find files via ./src path"
    );
}

/// In a fresh tempdir, put a `.rs` file inside `excluded_subdir` and a
/// visible `.rs` at the root, then collect — returning the found paths.
fn collect_with_excluded_subdir(excluded_subdir: &str) -> Vec<std::path::PathBuf> {
    let dir = tempfile::Builder::new()
        .prefix("rustqual_test_")
        .tempdir()
        .unwrap();
    let sub = dir.path().join(excluded_subdir);
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("excluded.rs"), "fn x() {}").unwrap();
    std::fs::write(dir.path().join("visible.rs"), "fn v() {}").unwrap();
    collect_rust_files(dir.path())
}

#[test]
fn collect_rust_files_excludes_hidden_and_target_dirs() {
    // Hidden (`.`-prefixed) and `target/` directories are skipped, but a
    // visible sibling file is still found. (label, excluded_subdir)
    for (label, excluded) in [("hidden dir", ".hidden"), ("target dir", "target")] {
        let files = collect_with_excluded_subdir(excluded);
        assert!(
            files
                .iter()
                .all(|f| !f.to_string_lossy().contains(excluded)),
            "case {label}: `{excluded}/` should be excluded"
        );
        assert!(
            !files.is_empty(),
            "case {label}: the visible sibling file should still be found"
        );
    }
}

#[test]
fn test_display_path_uses_forward_slashes() {
    let dir = tempdir_with_file("sub", "mod.rs", "fn f() {}");

    let parsed = read_and_parse_files(&collect_rust_files(dir.path()), dir.path());
    assert!(!parsed.is_empty());
    // Display path should use forward slashes, not backslashes
    assert!(
        !parsed[0].0.contains('\\'),
        "Display path should use forward slashes, got: {}",
        parsed[0].0
    );
}

#[test]
fn test_collect_rust_files_dotdot_path() {
    // Simulates `../other/src` — the ".." component should not be filtered as hidden
    let dir = tempdir_with_file("sub", "lib.rs", "fn f() {}");

    // Access via parent/../sub
    let dotdot_path = dir.path().join("sub").join("..").join("sub");
    let files = collect_rust_files(&dotdot_path);
    assert!(
        !files.is_empty(),
        "collect_rust_files should find files via ../sub path"
    );
}

#[test]
fn collected_files_come_back_in_a_fixed_order() {
    // The filesystem's `readdir` order differs between filesystems and
    // checkouts, and every map built from the file list inherits it. Sorted,
    // the same tree gives the same analysis on every machine.
    let dir = tempfile::Builder::new()
        .prefix("rustqual_test_")
        .tempdir()
        .unwrap();
    for name in [
        "crates/z.rs",
        "apps/b.rs",
        "crates/a.rs",
        "apps/a/mod.rs",
        "m.rs",
    ] {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "fn f() {}").unwrap();
    }
    let files = collect_rust_files(dir.path());
    let mut sorted = files.clone();
    sorted.sort();
    assert_eq!(files, sorted);
}

/// A file is named relative to the analysis root; a run over the file itself
/// names it as given, not by an empty path.
#[test]
fn display_path_names_a_file_relative_to_the_root_or_as_given() {
    use std::path::Path;
    let shown = |file: &str, base: &str| display_path(Path::new(file), Path::new(base));
    assert_eq!(shown("src/a.rs", "."), "src/a.rs");
    assert_eq!(shown("./src/a.rs", "."), "src/a.rs");
    assert_eq!(shown("proj/src/a.rs", "proj"), "src/a.rs");
    // The root is the file: a run over one file.
    assert_eq!(shown("src/a.rs", "src/a.rs"), "src/a.rs");
    assert_eq!(shown("./src/a.rs", "./src/a.rs"), "src/a.rs");
    assert_eq!(shown("/abs/src/a.rs", "/abs/src/a.rs"), "/abs/src/a.rs");
}
