//! What the walk of an analysed directory finds for cargo's answer: the
//! folders that hold a manifest, where the path rules may find a package
//! cargo does not list (a nested project, a vendored crate), and nowhere
//! else; and each linked `.rs` file, which the analysis reads by its link's
//! name while cargo names where it leads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The manifest folders and linked files below an analysed directory.
#[derive(Default, Clone)]
pub(super) struct Found {
    /// The folders below the root that hold a `Cargo.toml`, by their path
    /// from it (`""` for the root itself).
    pub(super) manifest_dirs: HashSet<String>,
    /// Each linked `.rs` file by where it leads, canonical: its names under
    /// the root.
    pub(super) linked: HashMap<PathBuf, Vec<String>>,
}

/// One walk of `root`, not inside a folder named `target` or a hidden one,
/// which hold no package of the analysis, and not into linked folders, as
/// the analysis does not enter them.
/// Operation: one walk.
pub(super) fn walk(root: &Path) -> Found {
    let skipped = |entry: &walkdir::DirEntry| {
        let name = entry.file_name().to_string_lossy();
        let folder = entry.depth() > 0 && entry.file_type().is_dir();
        folder && (name == "target" || name.starts_with('.'))
    };
    let walk = walkdir::WalkDir::new(root).into_iter();
    let entries = walk.filter_entry(|e| !skipped(e)).filter_map(Result::ok);
    let name = |path: &Path| {
        let rest = path.strip_prefix(root).ok()?;
        Some(super::super::filesystem::slashed(rest))
    };
    let mut found = Found::default();
    for entry in entries {
        // A manifest that is a link is read through it, as cargo reads it.
        let is_file = || std::fs::metadata(entry.path()).is_ok_and(|m| m.is_file());
        if entry.file_name() == "Cargo.toml" && is_file() {
            let dir = entry.path().parent().and_then(name);
            found.manifest_dirs.extend(dir);
        }
        let rust = entry.path().extension().is_some_and(|e| e == "rs");
        if entry.path_is_symlink() && rust && is_file() {
            let real = std::fs::canonicalize(entry.path()).ok();
            let names = real.map(|real| found.linked.entry(real).or_default());
            names
                .into_iter()
                .for_each(|names| names.extend(name(entry.path())));
        }
    }
    found
}
