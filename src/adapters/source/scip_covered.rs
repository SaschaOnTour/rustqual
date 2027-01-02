//! What a stamp of an index covers: every document the index lists (hidden
//! folders and links alike, but not what cargo builds into its target
//! directory; an index is used only where it was made for the whole
//! workspace, so these are the code of every member), and every setting
//! cargo reads to build its workspace, as
//! `cargo metadata` names the workspace around the index's project: each
//! package's manifest and target roots (build script, binaries, tests, …),
//! the workspace manifest and lock
//! file, the settings of cargo, the toolchain and rust-analyzer in every
//! package folder and in the project folder and each one above it, and
//! cargo's own settings; and where every link in the workspace that leads to
//! a document points, since an index lists where a link led, not the link (a
//! module reached through `src/driver` is listed as `src/one/mod.rs`). Not the files an analysis
//! happens to look at: a stamp says what the index was made from, whoever
//! asks.

use super::cargo_metadata::{build_inputs, BuildInputs};
use super::scip_stamp::{content_hash, file_hash, Hashes};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// The files a stamp covers, by the name it gives each.
pub(super) struct Covered {
    /// By their name in the index.
    pub(super) documents: BTreeMap<String, PathBuf>,
    /// By their path from the project's folder.
    pub(super) settings: BTreeMap<String, PathBuf>,
    /// Every link in the workspace that leads to a document, as `<path from
    /// the project's folder> (link)`, with the hash of where it points.
    pub(super) links: BTreeMap<String, String>,
}

impl Covered {
    /// Every file covered.
    /// Operation: both kinds chained.
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        let all = self.documents.values().chain(self.settings.values());
        all.cloned().collect()
    }
}

/// What a folder may hold that changes how the code in and below it is
/// built or read.
const IN_FOLDERS: [&str; 5] = [
    ".cargo/config",
    ".cargo/config.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "rust-analyzer.toml",
];

/// What cargo's own folder holds that changes every build.
const IN_CARGO_HOME: [&str; 2] = ["config", "config.toml"];

/// The files a stamp of an index of the project at `base`, listing
/// `documents`, covers. An error where cargo cannot describe the workspace,
/// where it has no lock file, where a local package outside it may be
/// built into it, or where a member lies outside the indexed folder (an
/// indexer lists no file there, so nothing would notice a change there).
/// Integration: cargo, then the three kinds of file.
pub(super) fn covered(base: &Path, documents: &[String]) -> Result<Covered, String> {
    let inputs = build_inputs(base)?;
    local_packages_known(&inputs)?;
    members_inside(base, &inputs)?;
    let documents = documents_of(base, documents, &inputs.target_directory);
    Ok(Covered {
        links: links_of(base, &inputs, documents.values())?,
        settings: settings_of(base, &inputs)?,
        documents,
    })
}

/// Every link in the workspace that leads to one of the `documents` or to a
/// folder holding one, by its name from `base` with where it points, hashed:
/// turned elsewhere, it leads to none and is gone from the stamp. Not in a
/// build's output folder (the target directory, one with a `CACHEDIR.TAG`) or
/// a hidden folder, and not followed; a link that leads
/// to no document (a build's `result`, `node_modules`) changes nothing the
/// index says. An error for a name that is no text.
/// Operation: one walk.
fn links_of<'p>(
    base: &Path,
    inputs: &BuildInputs,
    documents: impl Iterator<Item = &'p PathBuf>,
) -> Result<BTreeMap<String, String>, String> {
    let real: Vec<PathBuf> = documents.filter_map(|d| d.canonicalize().ok()).collect();
    let leads_to_one = |link: &Path| {
        let to = link.canonicalize().ok();
        to.is_some_and(|to| real.iter().any(|d| d.starts_with(&to)))
    };
    // A build's output folder holds no document: cargo marks each one with
    // a `CACHEDIR.TAG` (a nested workspace's `target`, `fuzz/target`).
    let skipped = |e: &walkdir::DirEntry| {
        let hidden = e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.');
        let built =
            || e.path() == inputs.target_directory || e.path().join("CACHEDIR.TAG").is_file();
        e.file_type().is_dir() && (hidden || built())
    };
    let base = resolved(base);
    let walk = walkdir::WalkDir::new(&inputs.workspace_root).sort_by_file_name();
    let entries = walk.into_iter().filter_entry(|e| !skipped(e));
    let links = entries
        .filter_map(Result::ok)
        .filter(|e| e.path_is_symlink());
    let mut found = BTreeMap::new();
    for entry in links.filter(|e| leads_to_one(e.path())) {
        let name = relative_name(&resolved(entry.path()), &base)?;
        let points = std::fs::read_link(entry.path()).map_err(|e| e.to_string())?;
        let hash = content_hash(points.as_os_str().as_encoded_bytes());
        found.insert(format!("{name} (link)"), hash);
    }
    Ok(found)
}

/// The hash of each of `files` there is, by its name. An error for one that
/// stands there but is no regular file or cannot be read.
/// Operation: one hash per file.
pub(super) fn hashes(files: &BTreeMap<String, PathBuf>) -> Result<Hashes, String> {
    let mut hashes = BTreeMap::new();
    for (name, path) in files {
        if let Some(hash) = file_hash(path)? {
            hashes.insert(name.clone(), hash);
        }
    }
    Ok(Hashes(hashes))
}

/// Each local package the lock file lists (one without a `source`) must be
/// one of the workspace: a `path` dependency outside it is built into the
/// code, and no document of the index shows a change there.
/// Operation: read the lock file, compare by name and version.
fn local_packages_known(inputs: &BuildInputs) -> Result<(), String> {
    let lock = inputs.workspace_root.join("Cargo.lock");
    let no_lock = || {
        format!(
            "{} is no regular file; build the workspace once, or run `cargo generate-lockfile`",
            lock.display()
        )
    };
    let is_file = std::fs::metadata(&lock).is_ok_and(|meta| meta.is_file());
    let text = is_file
        .then(|| std::fs::read_to_string(&lock).ok())
        .flatten()
        .ok_or_else(no_lock)?;
    let table: toml::Table = text
        .parse()
        .map_err(|e| format!("{}: {e}", lock.display()))?;
    let listed = table.get("package").and_then(|v| v.as_array());
    let field = |package: &toml::Value, key: &str| {
        let value = package.get(key).and_then(|v| v.as_str());
        value.unwrap_or_default().to_string()
    };
    let known = |name: &str, version: &str| {
        let same =
            |p: &&super::cargo_metadata::LocalPackage| p.name == name && p.version == version;
        inputs.packages.iter().any(|p| same(&p))
    };
    let local = listed
        .into_iter()
        .flatten()
        .filter(|p| p.get("source").is_none());
    let mut outside: Vec<String> = local
        .map(|p| (field(p, "name"), field(p, "version")))
        .filter(|(name, version)| !known(name, version))
        .map(|(name, version)| format!("{name} {version}"))
        .collect();
    outside.sort();
    match outside.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "{} lists local packages outside the workspace, which a stamp cannot cover: {}",
            lock.display(),
            outside.join(", ")
        )),
    }
}

/// Where cargo describes the workspace at `base`: whether its package
/// folders and target roots lie inside `base` (`members_inside`).
/// Operation: cargo's answer, then the check.
pub(super) fn members_of(base: &Path) -> Option<Result<(), String>> {
    let inputs = build_inputs(base).ok()?;
    Some(members_inside(base, &inputs))
}

/// Every package of the workspace and every target root must lie in the
/// folder the index was made of: an indexer lists no file outside it
/// (`members = ["../second"]`, a member linked from elsewhere, `[lib] path =
/// "../../lib.rs"`), so a module there could change unseen.
/// Operation: the folders and roots, then the check.
fn members_inside(base: &Path, inputs: &BuildInputs) -> Result<(), String> {
    let packages = inputs.packages.iter();
    let paths = packages.flat_map(|p| {
        let folder = p.manifest.parent().map(Path::to_path_buf);
        folder.into_iter().chain(p.target_roots.iter().cloned())
    });
    outside_the_index(base, paths)
}

/// An error naming those of `paths` that lie outside the folder `base`:
/// folders followed through links (a member folder that is a link to
/// elsewhere lies where it leads), a file in its folder so followed, the file
/// itself not (its modules lie beside the name it is built by, and its own
/// contents are read through the link).
/// Operation: filter.
pub(super) fn outside_the_index(
    base: &Path,
    paths: impl Iterator<Item = PathBuf>,
) -> Result<(), String> {
    let real = |path: &Path| match path.is_dir() {
        true => path.canonicalize().unwrap_or_else(|_| resolved(path)),
        false => resolved(path),
    };
    let base = real(base);
    let outside: Vec<String> = paths
        .filter(|path| !real(path).starts_with(&base))
        .map(|path| path.display().to_string())
        .collect();
    match outside.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "code of the workspace lies outside the indexed folder {}, whose files no index lists: {}; an index is not used there",
            base.display(),
            outside.join(", ")
        )),
    }
}

/// The documents by their names in the index, but those in the target
/// directory: what a build writes there changes on every build.
/// Operation: filter.
fn documents_of(base: &Path, documents: &[String], target: &Path) -> BTreeMap<String, PathBuf> {
    let target = resolved(target);
    let path = |name: &String| resolved(&base.join(name));
    let outside = |(_, path): &(&String, PathBuf)| !path.starts_with(&target);
    let paths = documents.iter().map(|name| (name, path(name)));
    paths
        .filter(outside)
        .map(|(name, path)| (name.clone(), path))
        .collect()
}

/// The settings, each named by its path from `base` or, for cargo's own,
/// from `$CARGO_HOME`. An error for a name that is no text.
/// Operation: collect the paths, then name each.
fn settings_of(base: &Path, inputs: &BuildInputs) -> Result<BTreeMap<String, PathBuf>, String> {
    let in_folder = |folder: &Path| IN_FOLDERS.map(|name| folder.join(name));
    let package_folders = inputs
        .packages
        .iter()
        .filter_map(|package| package.manifest.parent());
    let manifests = inputs.packages.iter().map(|p| p.manifest.clone());
    let roots = inputs.packages.iter().flat_map(|p| p.target_roots.clone());
    let workspace = ["Cargo.toml", "Cargo.lock"].map(|name| inputs.workspace_root.join(name));
    let base = resolved(base);
    let mut paths: Vec<PathBuf> = manifests.chain(roots).chain(workspace).collect();
    paths.extend(package_folders.flat_map(in_folder));
    paths.extend(base.ancestors().flat_map(in_folder));
    let mut settings = BTreeMap::new();
    for path in paths {
        let path = resolved(&path);
        let name = relative_name(&path, &base)?;
        settings.insert(name, path);
    }
    if let Some(home) = cargo_home() {
        for name in IN_CARGO_HOME {
            settings.insert(format!("$CARGO_HOME/{name}"), home.join(name));
        }
    }
    Ok(settings)
}

/// Where cargo keeps its own settings.
/// Operation: environment lookup.
fn cargo_home() -> Option<PathBuf> {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    home.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))
}

/// `path` with its folder resolved where it exists (so `base`, resolved, is
/// a prefix however the path was spelled) and its own name kept: a link is
/// named as the link, and read through.
/// Operation: path arithmetic.
pub(super) fn resolved(path: &Path) -> PathBuf {
    let plain = lexical(path);
    let (Some(folder), Some(name)) = (plain.parent(), plain.file_name()) else {
        return plain;
    };
    match folder.canonicalize() {
        Ok(folder) => folder.join(name),
        Err(_) => plain,
    }
}

/// `path` from `base`, both absolute, with `/` between the parts and `..`
/// where it lies above; an error where a part is no text (it could not be
/// written into a stamp and read back as the same name).
/// Operation: common prefix, then the rest.
pub(super) fn relative_name(path: &Path, base: &Path) -> Result<String, String> {
    let parts: Vec<Component<'_>> = path.components().collect();
    let below: Vec<Component<'_>> = base.components().collect();
    let common = parts.iter().zip(&below).take_while(|(a, b)| a == b).count();
    let up = below.len() - common;
    let mut names: Vec<&str> = std::iter::repeat_n("..", up).collect();
    for part in &parts[common..] {
        let name = part.as_os_str().to_str();
        names.push(name.ok_or_else(|| format!("{} is no UTF-8 name", path.display()))?);
    }
    Ok(names.join("/"))
}

/// `path` made absolute, `.` and `..` resolved by their names.
/// Operation: fold over the components.
pub(super) fn lexical(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut plain = PathBuf::new();
    for part in full.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if plain.pop() => {}
            other => plain.push(other),
        }
    }
    plain
}
