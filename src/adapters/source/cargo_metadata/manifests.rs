//! The folders below an analysed directory that hold a manifest: where the
//! path rules may find a package cargo does not list (a nested project, a
//! vendored crate), and nowhere else.

use std::collections::HashSet;
use std::path::Path;

/// The folders below `root` that hold a `Cargo.toml`, by their path from it
/// (`""` for `root` itself); not inside a folder named `target` or a hidden
/// one, which hold no package of the analysis.
/// Operation: one walk.
pub(super) fn manifest_dirs(root: &Path) -> HashSet<String> {
    let skipped = |entry: &walkdir::DirEntry| {
        let name = entry.file_name().to_string_lossy();
        let folder = entry.depth() > 0 && entry.file_type().is_dir();
        folder && (name == "target" || name.starts_with('.'))
    };
    let walk = walkdir::WalkDir::new(root).into_iter();
    let entries = walk.filter_entry(|e| !skipped(e)).filter_map(Result::ok);
    // A manifest that is a link is read through it, as cargo reads it.
    let is_file = |e: &walkdir::DirEntry| std::fs::metadata(e.path()).is_ok_and(|m| m.is_file());
    let manifests = entries.filter(|e| e.file_name() == "Cargo.toml" && is_file(e));
    let dir = |entry: walkdir::DirEntry| {
        let folder = entry
            .path()
            .parent()?
            .strip_prefix(root)
            .ok()?
            .to_path_buf();
        Some(super::super::filesystem::slashed(&folder))
    };
    manifests.filter_map(dir).collect()
}
