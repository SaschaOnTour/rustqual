//! A coverage report's files, named as the analysis names them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::lcov::{parse_lcov, LcovFileData};

/// The report at `path`, with each file named as the analysis of `root`
/// names it, and only the files under analysis. `cargo llvm-cov` writes
/// absolute paths, other tools paths relative to where they ran; looked up
/// as written, they matched nothing and the checks never fired. Why not, if
/// the report cannot be read. `analysed` holds each file's source, which
/// turns a JSON export's byte columns into the analysis's character ones.
/// Integration: parse, then re-key, then count columns in characters.
pub(crate) fn read_report(
    path: &Path,
    root: &Path,
    analysed: &HashMap<&str, &str>,
) -> Result<HashMap<String, LcovFileData>, String> {
    let report = parse_lcov(path)?;
    let mut keyed = keyed_by_analysed_file(report, root, analysed);
    keyed.iter_mut().for_each(|(file, data)| {
        if let Some(source) = analysed.get(file.as_str()) {
            in_characters(data, source);
        }
    });
    Ok(keyed)
}

/// The 1-based column `llvm-cov` gives in bytes, counted in characters as
/// the analysis counts them (`Größe` is five characters, seven bytes). A
/// column that is no place in `source` is dropped: the run is then placed
/// by its line alone.
/// Operation: one pass over the runs.
fn in_characters(data: &mut LcovFileData, source: &str) {
    // rustc and `syn` leave a byte-order mark out of line 1.
    let lines: Vec<&str> = source.trim_start_matches('\u{feff}').lines().collect();
    let counted = |line: Option<usize>, column: Option<usize>| -> Option<usize> {
        let text = lines.get(line?.checked_sub(1)?)?;
        let before = text.get(..column?.checked_sub(1)?)?;
        Some(before.chars().count() + 1)
    };
    let functions = std::mem::take(&mut data.functions);
    for ((symbol, line, column), hits) in functions {
        let column = column.and_then(|c| counted(line, Some(c)));
        *data.functions.entry((symbol, line, column)).or_insert(0) += hits;
    }
}

/// The report's files renamed by `seen_from_root`, those not analysed left
/// out. Two spellings of one file become one entry, their runs added up.
/// Operation: one pass over the files.
fn keyed_by_analysed_file(
    report: HashMap<String, LcovFileData>,
    root: &Path,
    analysed: &HashMap<&str, &str>,
) -> HashMap<String, LcovFileData> {
    // An empty root (a `Config` no CLI filled in) is the working directory.
    let root = match root.as_os_str().is_empty() {
        true => Path::new("."),
        false => root,
    };
    let base = root.canonicalize().ok();
    let cwd = std::env::current_dir().ok();
    let rename = |file: &str| seen_from_root(file, root, base.as_deref(), cwd.as_deref());
    let mut out: HashMap<String, LcovFileData> = HashMap::new();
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
    let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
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
