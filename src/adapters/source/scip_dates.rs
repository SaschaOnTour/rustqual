//! Whether an index without a stamp is older than what it was made from, by
//! the times of the files: those analysed, those the index knows, and the
//! settings they are built by, up to the workspace.

use super::scip_inputs::{shown_from, ReadIndex};
use super::scip_workspace::{is_workspace_manifest, workspace_of};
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
    built_from: Option<&[PathBuf]>,
) -> Vec<String> {
    let generated = read.base.join("target");
    let mut inputs = inputs_of(root, &generated, &[analysed, &read.files].concat());
    // The settings of every package of the workspace: a sister package's
    // feature changes what a name means. And the roots of its targets: a new
    // test or binary may call what looked unused, a new `build.rs` set a
    // `cfg`. As cargo says where it was asked, else as it finds them.
    let top = workspace_of(&read.base);
    let files = project_files(&top);
    let canonical = |path: &Path| path.canonicalize().ok();
    match built_from {
        Some(built_from) => {
            // What cargo does not list (an excluded path dependency, the
            // index's workspace where cargo answered for a nested project)
            // is still judged by the path rules.
            let listed: BTreeSet<PathBuf> =
                built_from.iter().filter_map(|m| canonical(m)).collect();
            let manifests = manifests_among(&files);
            let unlisted = |file: &PathBuf| {
                let manifest = nearest_manifest(file, &manifests);
                manifest.is_none_or(|m| canonical(&m).is_none_or(|m| !listed.contains(&m)))
            };
            let guessed = settings_and_targets(files.clone());
            let guessed = guessed.into_iter().filter(|f| !is_rust(f) || unlisted(f));
            inputs.extend(guessed.chain(built_from.iter().cloned()));
        }
        None => inputs.extend(settings_and_targets(files)),
    }
    let mut newer = files_newer_than(Path::new(path), root, &inputs);
    newer.sort();
    newer.dedup();
    newer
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
    let generated = read.base.join("target");
    let inputs = inputs_of(root, &generated, &[analysed, &read.files].concat());
    let all: Vec<PathBuf> = covered.iter().cloned().chain(inputs).collect();
    let mut newer = files_newer_than(Path::new(path), root, &all);
    newer.sort();
    newer.dedup();
    newer
}

/// Whether a walk for the project's files passes over `entry`: a folder
/// named `target` (a build's output, a fixture's too) or hidden (but `.cargo`;
/// another worktree, a tool's cache).
/// Operation: name comparisons.
fn left_out(entry: &walkdir::DirEntry) -> bool {
    let name = entry.file_name().to_string_lossy();
    let hidden = name.starts_with('.') && name != ".cargo";
    entry.depth() > 0 && entry.file_type().is_dir() && (name == "target" || hidden)
}

/// The files below `top` a build reads: every Rust file and every setting,
/// by their path from `top`, sorted, through links. What `left_out` says is
/// left out. Only their times are read.
/// Operation: one walk, own calls in closures.
fn project_files(top: &Path) -> Vec<(String, PathBuf)> {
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
    let walk = walkdir::WalkDir::new(top).follow_links(true);
    let walk = walk.sort_by_file_name().into_iter();
    let entries = walk.filter_entry(|e| !left_out(e)).filter_map(Result::ok);
    // Through links: a linked manifest is read as its target.
    let regular = |e: &walkdir::DirEntry| std::fs::metadata(e.path()).is_ok_and(|m| m.is_file());
    let files = entries.filter(|e| regular(e) && wanted(e.path()));
    let named = |entry: walkdir::DirEntry| {
        let below = entry.path().strip_prefix(top).unwrap_or(entry.path());
        let name = super::filesystem::slashed(below);
        (name, entry.into_path())
    };
    files.map(named).collect()
}

/// Whether `file` is a Rust file.
/// Operation: extension test.
fn is_rust(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "rs")
}

/// The manifests among `files`.
/// Operation: filter.
fn manifests_among(files: &[(String, PathBuf)]) -> BTreeSet<PathBuf> {
    let files = files.iter().map(|(_, f)| f);
    let manifests = files.filter(|f| f.file_name().is_some_and(|n| n == "Cargo.toml"));
    manifests.cloned().collect()
}

/// The one of `manifests` nearest above `file`.
/// Operation: search upwards.
fn nearest_manifest(file: &Path, manifests: &BTreeSet<PathBuf>) -> Option<PathBuf> {
    let above = file.ancestors().skip(1).map(|dir| dir.join("Cargo.toml"));
    above.into_iter().find(|m| manifests.contains(m))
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

/// Of the files of a workspace, its settings and the roots of the targets
/// cargo finds by itself in each package: `build.rs`, `src/lib.rs`,
/// `src/main.rs`, and what `src/bin`, `tests`, `examples` and `benches`
/// hold directly or as `<name>/main.rs`.
/// Operation: nearest package folder and path patterns.
fn settings_and_targets(files: Vec<(String, PathBuf)>) -> Vec<PathBuf> {
    let packages: BTreeSet<&Path> = files
        .iter()
        .filter(|(_, file)| file.file_name().is_some_and(|n| n == "Cargo.toml"))
        .filter_map(|(_, file)| file.parent())
        .collect();
    let is_target = |file: &Path| {
        let nearest = file.ancestors().skip(1).find(|dir| packages.contains(dir));
        let rest = nearest.and_then(|dir| file.strip_prefix(dir).ok());
        let parts: Vec<String> = rest
            .into_iter()
            .flat_map(|rest| rest.iter())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        matches!(
            parts.as_slice(),
            ["build.rs"]
                | ["src", "lib.rs" | "main.rs"]
                | ["src", "bin", _]
                | ["src", "bin", _, "main.rs"]
                | ["tests" | "examples" | "benches", _]
                | ["tests" | "examples" | "benches", _, "main.rs"]
        )
    };
    let wanted = |file: &PathBuf| !is_rust(file) || is_target(file);
    let files = files.iter().map(|(_, file)| file);
    files.filter(|file| wanted(file)).cloned().collect()
}

/// What an index of the `files` under `root` or outside of it was made from:
/// those written by hand (not in `generated`, cargo's default target folder
/// of its project), and the settings they are built by. A feature may
/// change what a name means, too.
/// Operation: chains of paths, own calls in closures.
fn inputs_of(root: &Path, generated: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    // A build writes some of its own.
    let by_hand = |file: &&PathBuf| !file.starts_with(generated);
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
