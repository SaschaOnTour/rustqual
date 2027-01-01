//! Whether an index without a stamp is older than what it was made from, by
//! the times of the files: those analysed, those the index knows, and the
//! settings they are built by, up to the workspace.

use super::scip_inputs::{shown_from, ReadIndex};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The files written after the index at `path` that it may have been made
/// from, by the names the analysis gives them.
/// Operation: the inputs, then their times, own calls in closures.
pub(super) fn newer_inputs(
    path: &str,
    root: &Path,
    analysed: &[PathBuf],
    read: &ReadIndex,
) -> Vec<String> {
    let mut inputs = inputs_of(root, &[analysed, &read.files].concat());
    // The settings of every package of the workspace: a sister package's
    // feature changes what a name means.
    let top = workspace_of(&read.base);
    let settings = project_files(&top).into_iter().map(|(_, file)| file);
    inputs.extend(settings.filter(|file| file.extension().is_none_or(|e| e != "rs")));
    files_newer_than(Path::new(path), root, &inputs)
}

/// `newer_inputs` for an index about to be stamped, with the files the stamp
/// will cover besides.
/// Integration: both sets of inputs, then their times.
pub(super) fn newer_than_stamped(
    path: &str,
    root: &Path,
    analysed: &[PathBuf],
    read: &ReadIndex,
    covered: &[PathBuf],
) -> Vec<String> {
    let inputs = inputs_of(root, &[analysed, &read.files].concat());
    let all: Vec<PathBuf> = covered.iter().cloned().chain(inputs).collect();
    let mut newer = files_newer_than(Path::new(path), root, &all);
    newer.sort();
    newer.dedup();
    newer
}

/// Whether `manifest` is the manifest of a workspace, as cargo reads it:
/// a `workspace` key, however the TOML writes it. Only a regular file is
/// read: a pipe would block the run.
/// Operation: metadata, read, parse.
fn is_workspace_manifest(manifest: &Path) -> bool {
    let regular = std::fs::metadata(manifest).is_ok_and(|meta| meta.is_file());
    let text = regular
        .then(|| std::fs::read_to_string(manifest).ok())
        .flatten();
    let table = text.and_then(|text| text.parse::<toml::Table>().ok());
    table.is_some_and(|table| table.contains_key("workspace"))
}

/// The folder of the workspace `base` belongs to, or `base` itself.
/// Operation: search upwards, own call in the closure.
fn workspace_of(base: &Path) -> PathBuf {
    let base = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let is_workspace = |dir: &&Path| is_workspace_manifest(&dir.join("Cargo.toml"));
    let top = base.ancestors().find(is_workspace);
    top.unwrap_or(&base).to_path_buf()
}

/// The files below `top` a build reads: every Rust file and every setting,
/// by their path from `top`, sorted. A build's own output and hidden folders
/// (but `.cargo`) are left out. Only their times are read.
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
        let name = super::filesystem::slashed(below);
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

/// The settings above `root` it is built by: those up to its workspace, or
/// up to its package if there is none.
/// Operation: search upwards, own call in the closure.
fn settings_above(root: &Path) -> Vec<PathBuf> {
    let root = root.canonicalize().unwrap_or_default();
    let all: Vec<PathBuf> = root.ancestors().map(|dir| dir.join("Cargo.toml")).collect();
    let is_workspace = |manifest: &PathBuf| is_workspace_manifest(manifest);
    let last = all.iter().position(is_workspace);
    let last = last.or_else(|| all.iter().position(|manifest| manifest.exists()));
    let above = root.ancestors().take(last.map_or(0, |last| last + 1));
    let settings = |folder: &Path| SETTINGS.map(|name| folder.join(name));
    above.skip(1).flat_map(settings).collect()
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
