//! Whether a SCIP index is older than the code it was made from: which files
//! it was made from (`inputs_of`), which of them were written after it, and
//! the stamp that answers by content where the times say nothing.

use super::scip::Reader;
use super::scip_stamp::{self, Stamp};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

/// Write a stamp beside each index at `paths`: what its project is made of,
/// by content, so a copy of it restored later is fresh as long as that has
/// not changed, whatever the times. Refused for an index its stamp already
/// calls outdated, one older than its code, one that knows none of the
/// analysed files, and where a stamp would overwrite an index or something
/// that is no stamp: then none is written.
/// The paths of the stamps written.
/// Operation: prepare all, then publish, own calls in closures.
pub(crate) fn stamp(
    paths: &[String],
    root: &Path,
    analysed: &[PathBuf],
) -> Result<Vec<String>, String> {
    let prepare = |path: &String| prepared(path, paths, root, analysed);
    let stamps = paths.iter().map(prepare).collect::<Result<Vec<_>, _>>()?;
    scip_stamp::publish(&stamps)
}

/// The stamp of the index at `path` and where it goes, by the same
/// judgement reading it gives: its stamp first, its time where none speaks.
/// Operation: read, check, own calls in closures.
fn prepared(
    path: &String,
    paths: &[String],
    root: &Path,
    analysed: &[PathBuf],
) -> Result<(String, String), String> {
    let read = read_one(&mut Reader::default(), path, root)?;
    let full = |file: &PathBuf| file.canonicalize().unwrap_or_else(|_| file.clone());
    let known: HashSet<PathBuf> = read.files.iter().map(full).collect();
    if !analysed.iter().any(|file| known.contains(&full(file))) {
        return Err(format!(
            "the SCIP index {path} knows none of the analysed files: it was made from other code"
        ));
    }
    let target = scip_stamp::target(path);
    if paths.contains(&target) {
        return Err(format!(
            "{target} is one of the indexes given; it is not overwritten"
        ));
    }
    let top = workspace_of(&read.base);
    let files = project_files(&top);
    match scip_stamp::check(path, &read.bytes, || files.clone()) {
        Stamp::Fits => {}
        // An index written again may come out byte for byte the same (a
        // comment reworded); nothing tells it from a copy of the old one, so
        // only the one who wrote it can drop the stamp.
        Stamp::Changed(names) => {
            let names = shown_again(&top, root, names).join(", ");
            return Err(format!(
                "the SCIP index {path} is older than {names}, as its stamp says; write it again first, and if it comes out the same, delete {target}"
            ));
        }
        Stamp::Foreign => {
            return Err(format!("{target} is no stamp; it is not overwritten"));
        }
        // What is stamped now must be what the index was made of: no file of
        // the project, analysed or not, may be newer.
        Stamp::Silent => {
            let stamped = files.iter().map(|(_, file)| file.clone());
            let inputs = inputs_of(root, &[analysed, &read.files].concat());
            let all: Vec<PathBuf> = stamped.chain(inputs).collect();
            let newer = files_newer_than(Path::new(path), root, &all);
            if !newer.is_empty() {
                let mut newer = newer;
                newer.sort();
                newer.dedup();
                return Err(format!(
                    "the SCIP index {path} is older than {}; write it again first",
                    newer.join(", ")
                ));
            }
        }
    }
    Ok((target, scip_stamp::text(&read.bytes, &files)))
}

/// The folder of the workspace `base` belongs to, or `base` itself: what a
/// stamp covers, as a feature of a sister package may change a name.
/// Operation: search upwards.
fn workspace_of(base: &Path) -> PathBuf {
    let base = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let is_workspace = |dir: &&Path| {
        let text = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        text.lines()
            .any(|line| line.trim_start().starts_with("[workspace"))
    };
    let top = base.ancestors().find(is_workspace);
    top.unwrap_or(&base).to_path_buf()
}

/// The files below `top` a build reads: every Rust file and every setting,
/// by their path from `top`, sorted. A build's own output and hidden folders
/// (but `.cargo`) are left out.
/// Operation: one walk, own calls in closures.
fn project_files(top: &Path) -> Vec<(String, PathBuf)> {
    let skipped = |entry: &walkdir::DirEntry| {
        let name = entry.file_name().to_string_lossy();
        let hidden = name.starts_with('.') && name != ".cargo";
        entry.depth() > 0 && entry.file_type().is_dir() && (name == "target" || hidden)
    };
    let wanted = |path: &Path| {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        let in_cargo = path.parent().and_then(Path::file_name) == Some(".cargo".as_ref());
        let setting = SETTINGS
            .iter()
            .any(|s| s.rsplit('/').next() == Some(&*name));
        let setting = setting && (in_cargo || !name.starts_with("config"));
        path.extension().is_some_and(|e| e == "rs") || setting
    };
    let walk = walkdir::WalkDir::new(top).sort_by_file_name().into_iter();
    let entries = walk.filter_entry(|e| !skipped(e)).filter_map(Result::ok);
    let files = entries.filter(|e| e.file_type().is_file() && wanted(e.path()));
    let named = |entry: walkdir::DirEntry| {
        let below = entry.path().strip_prefix(top).unwrap_or(entry.path());
        let name = below.to_string_lossy().replace('\\', "/");
        (name, entry.into_path())
    };
    files.map(named).collect()
}

/// What a folder may say about how its code is built: its manifest, the
/// settings of cargo, the versions of what it depends on and its compiler.
const SETTINGS: [&str; 6] = [
    "Cargo.toml",
    ".cargo/config.toml",
    ".cargo/config",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
];

/// The settings above `root` it is built by: those up to its workspace, or up to
/// its package if there is none.
/// Operation: search upwards, no own calls.
fn settings_above(root: &Path) -> Vec<PathBuf> {
    let root = root.canonicalize().unwrap_or_default();
    let all: Vec<PathBuf> = root.ancestors().map(|dir| dir.join("Cargo.toml")).collect();
    let is_workspace = |manifest: &PathBuf| {
        let text = std::fs::read_to_string(manifest).unwrap_or_default();
        text.lines()
            .any(|line| line.trim_start().starts_with("[workspace"))
    };
    let last = all.iter().position(is_workspace);
    let last = last.or_else(|| all.iter().position(|manifest| manifest.exists()));
    let above = root.ancestors().take(last.map_or(0, |last| last + 1));
    let settings = |folder: &Path| SETTINGS.map(|name| folder.join(name));
    above.skip(1).flat_map(settings).collect()
}

/// An index as read: its bytes, the files it knows that exist, and the
/// folder its names are relative to (its project, else the root).
pub(super) struct ReadIndex {
    pub(super) bytes: Vec<u8>,
    pub(super) files: Vec<PathBuf>,
    pub(super) base: PathBuf,
}

/// Read the index at `path` into `reader`.
/// Operation: read and decode, errors named.
pub(super) fn read_one(reader: &mut Reader, path: &str, root: &Path) -> Result<ReadIndex, String> {
    let named = |e: String| format!("cannot use the SCIP index {path}: {e}");
    let bytes = std::fs::read(path).map_err(|e| named(e.to_string()))?;
    let files = reader.read(&bytes, root).map_err(named)?;
    let base = reader.project.clone().unwrap_or_else(|| root.to_path_buf());
    Ok(ReadIndex { bytes, files, base })
}

/// What changed since the index at `path` was written: by content where its
/// stamp speaks for it, whatever the times; by time where none does.
/// Operation: the stamp, then the time check, own calls in closures.
pub(super) fn newer_inputs(
    path: &str,
    root: &Path,
    analysed: &[PathBuf],
    read: &ReadIndex,
) -> Vec<String> {
    let top = workspace_of(&read.base);
    match scip_stamp::check(path, &read.bytes, || project_files(&top)) {
        Stamp::Fits => Vec::new(),
        Stamp::Changed(names) => shown_again(&top, root, names),
        Stamp::Silent | Stamp::Foreign => {
            let mut inputs = inputs_of(root, &[analysed, &read.files].concat());
            // The settings of every package of the workspace, as a stamp has
            // them: a sister package's feature changes what a name means.
            let settings = project_files(&top).into_iter().map(|(_, file)| file);
            inputs.extend(settings.filter(|file| file.extension().is_none_or(|e| e != "rs")));
            files_newer_than(Path::new(path), root, &inputs)
        }
    }
}

/// What an index of the `files` under `root` or outside of it was made from:
/// those written by hand, and the settings they are built by. A feature may
/// change what a name means, too.
/// Operation: chains of paths, own calls in closures.
fn inputs_of(root: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    // A build writes some of its own.
    let by_hand = |file: &&PathBuf| !file.components().any(|c| c.as_os_str() == "target");
    let above = || settings_above(root);
    let folders = files.iter().flat_map(|file| file.ancestors().skip(1));
    let folders = folders.filter(|folder| folder.starts_with(root));
    let folders: BTreeSet<&Path> = folders.chain([root]).collect();
    let settings = |folder: &Path| SETTINGS.map(|name| folder.join(name));
    let here = folders.into_iter().flat_map(settings);
    let files = files.iter().filter(by_hand).cloned();
    files.chain(here).chain(above()).collect()
}

/// The `inputs` written after the file at `path`, by the names the analysis
/// gives them. Without times there are none.
/// Operation: filter over the inputs, own calls in closures.
fn files_newer_than(path: &Path, root: &Path, inputs: &[PathBuf]) -> Vec<String> {
    let written = |path: &Path| path.metadata().and_then(|m| m.modified()).ok();
    let Some(index) = written(path) else {
        return Vec::new();
    };
    let newer = inputs.iter().filter(|f| written(f) > Some(index));
    let shown = shown_from(root);
    newer.map(|file| shown(file)).collect()
}

/// The `names` of a stamp, relative to `base`, as the analysis of `root`
/// names those files.
/// Operation: map and sort, own call in the closure.
fn shown_again(base: &Path, root: &Path, names: Vec<String>) -> Vec<String> {
    let shown = shown_from(root);
    let mut names: Vec<String> = names.iter().map(|name| shown(&base.join(name))).collect();
    names.sort();
    names
}

/// `path` made absolute, `.` and `..` resolved by their names, as a stamp needs one
/// name for one file even where it does not exist.
/// Operation: fold over the components.
fn lexical(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut plain = PathBuf::new();
    for part in full.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if plain.pop() => {}
            other => plain.push(other),
        }
    }
    plain
}

/// How a file under `root` or outside of it is named: below the root by its
/// path from there. A file analysed alone is the root itself and goes by the
/// name the analysis gives it, however it arrived (as analysed or from the
/// index).
/// Operation: path arithmetic, no own calls.
fn shown_from(root: &Path) -> impl Fn(&Path) -> String + '_ {
    let full_root = root.canonicalize().unwrap_or_default();
    let plain_root = lexical(root);
    let alone = super::filesystem::display_path(root, root);
    move |file: &Path| {
        // However the root and the file are spelled (`.`, `src/..`, a full
        // path), one file has one name.
        let canonical = file.canonicalize().ok();
        let plain = lexical(file);
        let below = plain.strip_prefix(&plain_root).ok();
        let below = below.or_else(|| plain.strip_prefix(&full_root).ok());
        let below = below.or_else(|| canonical.as_deref()?.strip_prefix(&full_root).ok());
        match below {
            Some(rest) if rest.as_os_str().is_empty() => alone.clone(),
            Some(rest) => rest.to_string_lossy().replace('\\', "/"),
            None => plain.to_string_lossy().replace('\\', "/"),
        }
    }
}
