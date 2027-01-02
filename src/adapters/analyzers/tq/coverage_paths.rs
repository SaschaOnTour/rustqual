//! A coverage report's files, named as the analysis names them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use std::time::SystemTime;

use super::llvm_json::{parse_export, FileCoverage};
use crate::adapters::source::coverage_file::CoverageFile;

/// A coverage report as the analysis reads it: each analysed file's data,
/// and the analysed files written after the report, whose data is left out.
#[derive(Debug, Default)]
pub(crate) struct Report {
    pub files: HashMap<String, FileCoverage>,
    pub stale: Vec<String>,
}

/// The report `file` holds, with each file named as the analysis of `root`
/// names it, and only the files under analysis. `cargo llvm-cov` writes
/// absolute paths, a merged or hand-made export may hold paths relative to
/// where it was made; looked up as written, they matched nothing and the
/// checks never fired. Why not, if the report cannot be read. `analysed`
/// holds each file's source, which turns a JSON export's byte columns into
/// the analysis's character ones. A file written after the report is left
/// out: its lines and columns may have moved, and a zero at a place that
/// moved is a finding about other code.
/// Integration: parse, re-key, leave out what changed, count columns in
/// characters.
pub(crate) fn read_report(
    file: &CoverageFile,
    root: &Path,
    analysed: &HashMap<&str, &str>,
) -> Result<Report, String> {
    let text = file.text.as_ref().map_err(Clone::clone)?;
    let mut files = keyed_by_analysed_file(parse_export(text)?, root, analysed);
    let stale = written_after(&mut files, root, file.written);
    files.iter_mut().for_each(|(file, data)| {
        if let Some(source) = analysed.get(file.as_str()) {
            data.in_characters(source);
        }
    });
    Ok(Report { files, stale })
}

/// The files of `files` written after `report` was, taken out of `files`,
/// sorted. Without a time for the report or for a file, nothing is known
/// about it, and it stays.
/// Operation: a filter over the files, file times read in closures.
fn written_after(
    files: &mut HashMap<String, FileCoverage>,
    root: &Path,
    report: Option<SystemTime>,
) -> Vec<String> {
    let root = match root.as_os_str().is_empty() {
        true => Path::new("."),
        false => root,
    };
    // A file analysed alone is the root itself.
    let on_disk = |file: &str| match root.is_file() {
        true => root.to_path_buf(),
        false => root.join(file),
    };
    let written = |file: &str| {
        std::fs::metadata(on_disk(file))
            .and_then(|m| m.modified())
            .ok()
    };
    let newer = |file: &&String| report.is_some() && written(file) > report;
    let mut stale: Vec<String> = files.keys().filter(newer).cloned().collect();
    stale.sort();
    stale.iter().for_each(|file| {
        files.remove(file);
    });
    stale
}

/// The report's files renamed by `seen_from_root`, those not analysed left
/// out. Two spellings of one file become one entry, their runs added up.
/// Operation: one pass over the files.
fn keyed_by_analysed_file(
    report: HashMap<String, FileCoverage>,
    root: &Path,
    analysed: &HashMap<&str, &str>,
) -> HashMap<String, FileCoverage> {
    // An empty root (a `Config` no CLI filled in) is the working directory.
    let root = match root.as_os_str().is_empty() {
        true => Path::new("."),
        false => root,
    };
    let base = root.canonicalize().ok();
    let cwd = std::env::current_dir().ok();
    let rename = |file: &str| seen_from_root(file, root, base.as_deref(), cwd.as_deref());
    let mut out: HashMap<String, FileCoverage> = HashMap::new();
    report
        .into_iter()
        .map(|(file, data)| (rename(&file), data))
        .filter(|(file, _)| analysed.contains_key(file.as_str()))
        .for_each(|(file, data)| out.entry(file).or_default().absorb(data));
    out
}

/// A report's path as the analysis names the file: relative to the root
/// (`base`, canonical), a relative path read from the working directory;
/// the root itself when it is the file. A file that exists elsewhere keeps
/// its full path, which no analysed file has: `src/lib.rs` read from above
/// the root is another file than the root's own. Only a relative path the
/// working directory does not hold is kept as written, read as relative to
/// the root.
/// Operation: path arithmetic.
fn seen_from_root(file: &str, root: &Path, base: Option<&Path>, cwd: Option<&Path>) -> String {
    let slashed = |path: &Path| crate::adapters::source::filesystem::slashed(path);
    let written = Path::new(file);
    let absolute = match written.is_absolute() {
        true => Some(written.to_path_buf()),
        false => cwd.map(|cwd| cwd.join(written)),
    };
    let existing = absolute
        .as_deref()
        .and_then(|path| path.canonicalize().ok());
    let resolved = existing.clone().or(absolute);
    let below = base
        .zip(resolved.as_deref())
        .and_then(|(base, path)| path.strip_prefix(base).ok().map(PathBuf::from));
    match (below, existing) {
        (Some(rest), _) if rest.as_os_str().is_empty() => {
            slashed(root.strip_prefix(".").unwrap_or(root))
        }
        (Some(rest), _) => slashed(&rest),
        (None, Some(elsewhere)) => slashed(&elsewhere),
        (None, None) => slashed(written.strip_prefix(".").unwrap_or(written)),
    }
}
