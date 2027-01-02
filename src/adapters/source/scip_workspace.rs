//! Which workspace an index was made for. One made for a member lists the
//! code of that member alone, while a change in another member (a return
//! type, a feature) gives its names another meaning: such an index is not
//! used. The workspace is found as cargo finds it, from the manifests.

use super::scip_inputs::ReadIndex;
use std::path::{Path, PathBuf};

/// Whether `manifest` is the manifest of a workspace, as cargo reads it:
/// a `workspace` key, however the TOML writes it. Only a regular file is
/// read: a pipe would block the run.
/// Operation: metadata, read, parse.
pub(super) fn is_workspace_manifest(manifest: &Path) -> bool {
    workspace_table(manifest).is_some()
}

/// The `workspace` table of `manifest`, as cargo reads it (see
/// `is_workspace_manifest`).
/// Operation: metadata, read, parse.
fn workspace_table(manifest: &Path) -> Option<toml::Table> {
    let workspace = manifest_table(manifest).and_then(|mut table| table.remove("workspace"));
    workspace.map(|w| w.as_table().cloned().unwrap_or_default())
}

/// The parsed `manifest`, if it is a regular file (see
/// `is_workspace_manifest`).
/// Operation: metadata, read, parse.
fn manifest_table(manifest: &Path) -> Option<toml::Table> {
    let regular = std::fs::metadata(manifest).is_ok_and(|meta| meta.is_file());
    let text = regular
        .then(|| std::fs::read_to_string(manifest).ok())
        .flatten();
    text.and_then(|text| text.parse::<toml::Table>().ok())
}

/// The folder of the workspace `base` belongs to, or `base` itself, as cargo
/// finds it: the folder its `package.workspace` (or `project.workspace`) names, else the nearest
/// folder at or above it whose manifest has a `workspace` that does not
/// `exclude` it, unless `members` names it as it is written.
/// Operation: search upwards, own calls in closures.
pub(super) fn workspace_of(base: &Path) -> PathBuf {
    let base = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let lexical = |dir: &Path, entry: &str| super::scip_covered::lexical(&dir.join(entry));
    let manifest = manifest_table(&base.join("Cargo.toml"));
    // `[project]` is the older name cargo still reads for `[package]`.
    let package = manifest
        .as_ref()
        .and_then(|m| m.get("package").or_else(|| m.get("project")));
    let named = package.and_then(|p| p.get("workspace")?.as_str());
    if let Some(named) = named {
        let top = lexical(&base, named);
        return top.canonicalize().unwrap_or(top);
    }
    let takes_in = |dir: &&Path| {
        let Some(workspace) = workspace_table(&dir.join("Cargo.toml")) else {
            return false;
        };
        let entries = |key: &str| {
            let entries = workspace.get(key).and_then(|e| e.as_array()).cloned();
            let entries = entries.into_iter().flatten();
            entries.filter_map(|e| Some(lexical(dir, e.as_str()?)))
        };
        let member = entries("members").any(|folder| folder == base);
        member || !entries("exclude").any(|folder| base.starts_with(folder))
    };
    let top = base.ancestors().find(takes_in);
    top.unwrap_or(&base).to_path_buf()
}

/// Why the index at `path` is not used, if it was made for a part of a
/// workspace: it lists the code of that part alone, and a change in another
/// member (a return type, a feature) changes what its names mean unseen.
/// Operation: one comparison, own call for the workspace.
pub(super) fn made_for_a_part(path: &str, read: &ReadIndex) -> Option<String> {
    let base = read
        .base
        .canonicalize()
        .unwrap_or_else(|_| read.base.clone());
    let top = workspace_of(&base);
    (top != base).then(|| {
        format!(
            "the SCIP index {path} was made for {}, a part of the workspace at {}: it does not list the code of the other members; make it at {}",
            base.display(),
            top.display(),
            top.display()
        )
    })
}
