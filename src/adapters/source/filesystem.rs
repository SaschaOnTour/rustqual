use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::config::Config;

/// Collect Rust source files from a path (file or directory).
/// Operation: file system logic with filtering.
pub(crate) fn collect_rust_files(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        if path.extension().is_some_and(|ext| ext == "rs") {
            return vec![path.to_path_buf()];
        } else {
            eprintln!("Warning: {} is not a Rust file", path.display());
            return vec![];
        }
    }

    // Sorted: `readdir` order differs between filesystems and checkouts, and
    // every map later built from this list inherits it — an OI verdict once
    // depended on whether `apps/` or `crates/` was read first.
    WalkDir::new(path)
        .sort_by_file_name()
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path().extension().is_some_and(|ext| ext == "rs")
                && !e.path().components().any(|c| {
                    let s = c.as_os_str().to_string_lossy();
                    s == "target" || (s.starts_with('.') && s != "." && s != "..")
                })
        })
        .map(|e| e.into_path())
        .collect()
}

/// Collect and filter Rust files for analysis.
/// Trivial: iterator chain with lenient closures.
pub(crate) fn collect_filtered_files(path: &Path, config: &Config) -> Vec<PathBuf> {
    collect_rust_files(path)
        .into_iter()
        // A file named on the command line is analysed even if a pattern of
        // `exclude_files` covers it: it was asked for by name.
        .filter(|f| f == path || !config.is_excluded_file(&display_path(f, path)))
        .collect()
}

/// The path findings name `file` by: relative to the analysis root, or as
/// given (without a leading `./`) when the root is the file itself, which a
/// run over one file makes it. Stripping a file from itself left `""`, so
/// such a run named no file.
/// Operation: path arithmetic.
pub(crate) fn display_path(file: &Path, base: &Path) -> String {
    let relative = file
        .strip_prefix(base)
        .ok()
        .filter(|rest| !rest.as_os_str().is_empty())
        .unwrap_or(file);
    let relative = relative.strip_prefix(".").unwrap_or(relative);
    slashed(relative)
}

/// A path spelled with `/` between its parts, as findings, indexes and stamps
/// name files. Only where `\\` separates parts (Windows) is it replaced: on
/// Unix it is a character of a name, and `src\\driver.rs` a file beside `src/`.
/// Integration: the text of the path.
pub(crate) fn slashed(path: &Path) -> String {
    slashed_text(&path.to_string_lossy())
}

/// `slashed` for a path already held as text.
/// Operation: the platform's separator replaced.
pub(crate) fn slashed_text(text: &str) -> String {
    #[cfg(windows)]
    let text = text.replace('\\', "/");
    text.to_string()
}

/// Read and parse all Rust files, returning parsed syntax trees with source.
/// Operation: parallel file reading with error handling logic.
pub(crate) fn read_and_parse_files(
    files: &[PathBuf],
    base_path: &Path,
) -> Vec<(String, String, syn::File)> {
    let file_contents: Vec<(String, String)> = {
        use rayon::prelude::*;
        files
            .par_iter()
            .filter_map(|file_path| {
                let source = match std::fs::read_to_string(file_path) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Warning: Could not read {}: {e}", file_path.display());
                        return None;
                    }
                };
                Some((display_path(file_path, base_path), source))
            })
            .collect()
    };

    file_contents
        .into_iter()
        .filter_map(|(path, source)| match syn::parse_file(&source) {
            Ok(syntax) => Some((path, source, syntax)),
            Err(e) => {
                eprintln!("Warning: Could not parse {path}: {e}");
                None
            }
        })
        .collect()
}
