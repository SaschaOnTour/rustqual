//! Rust-file discovery, exclude filtering, and read-and-parse.

use super::*;
use crate::adapters::source::filesystem::{
    collect_filtered_files, collect_rust_files, read_and_parse_files,
};
use crate::config::Config;
use std::fs;

#[test]
fn test_collect_rust_files_single_file() {
    let tmp = test_dir();
    let rs_file = tmp.path().join("test.rs");
    fs::write(&rs_file, "fn main() {}").unwrap();
    let files = collect_rust_files(&rs_file);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0], rs_file);
}

#[test]
fn test_collect_rust_files_non_rust_file() {
    let tmp = test_dir();
    let txt_file = tmp.path().join("test.txt");
    fs::write(&txt_file, "hello").unwrap();
    let files = collect_rust_files(&txt_file);
    assert!(files.is_empty());
}

#[test]
fn test_collect_rust_files_directory() {
    let tmp = test_dir();
    fs::write(tmp.path().join("a.rs"), "fn a() {}").unwrap();
    fs::write(tmp.path().join("b.rs"), "fn b() {}").unwrap();
    fs::write(tmp.path().join("c.txt"), "not rust").unwrap();
    let files = collect_rust_files(tmp.path());
    assert_eq!(files.len(), 2);
    assert!(files.iter().all(|f| f.extension().unwrap() == "rs"));
}

/// In a fresh tempdir, put a `.rs` inside `excluded_subdir` and a visible
/// `.rs` at the root, then collect — returning how many files were found.
fn collect_count_excluding(excluded_subdir: &str) -> usize {
    let tmp = test_dir();
    let sub = tmp.path().join(excluded_subdir);
    fs::create_dir(&sub).unwrap();
    fs::write(sub.join("excluded.rs"), "fn x() {}").unwrap();
    fs::write(tmp.path().join("visible.rs"), "fn v() {}").unwrap();
    collect_rust_files(tmp.path()).len()
}

#[test]
fn test_collect_rust_files_skips_target_and_hidden_dirs() {
    // `target/` and `.`-prefixed directories are excluded; only the visible
    // root file is collected.
    for excluded in ["target", ".hidden"] {
        assert_eq!(
            collect_count_excluding(excluded),
            1,
            "`{excluded}/` should be excluded, leaving only the visible file"
        );
    }
}

#[test]
fn test_collect_rust_files_empty_dir() {
    let tmp = test_dir();
    let files = collect_rust_files(tmp.path());
    assert!(files.is_empty());
}

#[test]
fn test_collect_filtered_files_no_exclude() {
    let tmp = test_dir();
    fs::write(tmp.path().join("a.rs"), "fn a() {}").unwrap();
    fs::write(tmp.path().join("b.rs"), "fn b() {}").unwrap();
    let config = Config::default();
    let files = collect_filtered_files(tmp.path(), &config);
    assert_eq!(files.len(), 2);
}

#[test]
fn test_collect_filtered_files_with_exclude() {
    let tmp = test_dir();
    let gen_dir = tmp.path().join("generated");
    fs::create_dir(&gen_dir).unwrap();
    fs::write(gen_dir.join("gen.rs"), "fn g() {}").unwrap();
    fs::write(tmp.path().join("main.rs"), "fn m() {}").unwrap();
    let mut config = Config::default();
    config.exclude_files = vec!["generated/**".into()];
    config.compile();
    let files = collect_filtered_files(tmp.path(), &config);
    assert_eq!(files.len(), 1);
}

#[test]
fn test_read_and_parse_files_valid() {
    let tmp = test_dir();
    let f1 = tmp.path().join("a.rs");
    let f2 = tmp.path().join("b.rs");
    fs::write(&f1, "fn a() {}").unwrap();
    fs::write(&f2, "fn b() { let x = 1; }").unwrap();
    let files = vec![f1, f2];
    let parsed = read_and_parse_files(&files, tmp.path());
    assert_eq!(parsed.len(), 2);
}

#[test]
fn test_read_and_parse_files_invalid_syntax() {
    let tmp = test_dir();
    let f = tmp.path().join("bad.rs");
    fs::write(&f, "fn broken( {}").unwrap();
    let files = vec![f];
    let parsed = read_and_parse_files(&files, tmp.path());
    assert!(parsed.is_empty(), "Invalid syntax should be skipped");
}

#[test]
fn test_read_and_parse_files_missing_file() {
    let tmp = test_dir();
    let f = tmp.path().join("nonexistent.rs");
    let files = vec![f];
    let parsed = read_and_parse_files(&files, tmp.path());
    assert!(parsed.is_empty(), "Missing file should be skipped");
}
