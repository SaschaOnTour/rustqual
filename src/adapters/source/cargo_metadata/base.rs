//! Where the analysis root is, to name cargo's absolute paths as the
//! analysis names its files.

use std::path::{Component, Path, PathBuf};

use super::manifests;

/// Where the analysis root is, to name cargo's absolute paths by it.
pub(super) struct Base {
    /// The analysis root, canonical.
    root: PathBuf,
    /// The workspace root as cargo writes it, and canonical.
    workspace: Option<(PathBuf, PathBuf)>,
    /// A run over one file: the file, canonical, and its name as given.
    file: Option<(PathBuf, String)>,
    /// A run over one file: the file in its folder, canonical, without
    /// following the file itself (a `tests/smoke.rs` that links elsewhere is
    /// in `tests/`).
    written: Option<PathBuf>,
    /// In a run over a directory, the folders below it holding a manifest.
    pub(super) manifest_dirs: std::collections::HashSet<String>,
}

impl Base {
    /// Operation: canonicalisation.
    pub(super) fn new(root: &Path, workspace: Option<&Path>, display: Option<&str>) -> Self {
        let canonical = |path: &Path| std::fs::canonicalize(path).ok();
        let root_canon = canonical(root).unwrap_or_else(|| root.to_path_buf());
        let workspace = workspace.and_then(|raw| Some((raw.to_path_buf(), canonical(raw)?)));
        let file = match root_canon.is_file() {
            true => Some((root_canon.clone(), display.unwrap_or_default().to_string())),
            false => None,
        };
        let in_folder = || {
            let folder = std::path::absolute(root).ok()?;
            Some(canonical(folder.parent()?)?.join(root.file_name()?))
        };
        let manifest_dirs = match root_canon.is_dir() {
            true => manifests::manifest_dirs(root),
            false => Default::default(),
        };
        Self {
            root: root_canon,
            workspace,
            written: file.as_ref().and_then(|_| in_folder()),
            manifest_dirs,
            file,
        }
    }

    /// The directory `dir` as the walk names it, where links lead, if it
    /// lies under the root; in a run over one file, `""` for one that holds
    /// the file where it is `placed`.
    /// Operation: lexical rebase.
    pub(super) fn relative_dir(&self, dir: &Path, placed: Option<&Path>) -> Option<String> {
        let Some(placed) = placed.filter(|_| self.file.is_some()) else {
            let real = self.relative(&self.real(dir));
            return real.or_else(|| self.relative(dir));
        };
        placed.starts_with(self.real(dir)).then(String::new)
    }

    /// In a run over one file, where it stands for the package folders
    /// `dirs`: as written, where one of them holds it so (its package is the
    /// one whose folder it is in, whatever a link makes of it), else followed
    /// through links.
    /// Operation: filter.
    pub(super) fn placed(&self, dirs: &[PathBuf]) -> Option<PathBuf> {
        let (file, _) = self.file.as_ref()?;
        let held = |file: &Path| dirs.iter().any(|dir| file.starts_with(dir));
        let written = self.written.clone().filter(|written| held(written));
        Some(written.unwrap_or_else(|| file.clone()))
    }

    /// In a run over one file, its name and its path from the nearest of the
    /// package folders `dirs` that holds it where it is `placed`.
    /// Operation: filter, maximum, path arithmetic.
    pub(super) fn alone(&self, dirs: &[PathBuf]) -> Option<(String, String)> {
        let (_, display) = self.file.as_ref()?;
        let placed = self.placed(dirs)?;
        let holding = dirs.iter().filter(|dir| placed.starts_with(dir));
        let nearest = holding.max_by_key(|dir| dir.components().count())?;
        let rest = placed.strip_prefix(nearest).ok()?;
        Some((display.clone(), super::super::filesystem::slashed(rest)))
    }

    /// In a run over a directory, the folder of a package outside it whose
    /// files cargo places there: one with a target in the directory, or, where
    /// the directory holds no package, the package nearest around it. Its
    /// targets, modules and lint level go by its folder, which no name the
    /// analysis gives reaches. A directory holding packages is theirs (`crates/`
    /// of a workspace whose root is a package too); a module the package
    /// around mounts into it by `#[path]` is judged without that package's
    /// lint level, a documented limit: which file a package mounts is known
    /// only from its own files, and refusing every directory with a Rust file
    /// outside its packages refused a folder of members beside a `trybuild`
    /// input. Folders are compared where links lead, as the root is (a member
    /// folder `sub` linking to `physical` is the member's), roots where the
    /// walk reads them (`walked`: a root that links out of the directory is
    /// still read in it).
    /// Operation: filter, maximum.
    pub(super) fn package_above(&self, value: &serde_json::Value) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        let packages = value.get("packages").and_then(|v| v.as_array());
        let roots = |package: &serde_json::Value| {
            let targets = package.get("targets").and_then(|v| v.as_array());
            let roots = targets.into_iter().flatten();
            let root =
                |t: &serde_json::Value| Some(self.walked(Path::new(t.get("src_path")?.as_str()?)));
            roots.filter_map(root).collect::<Vec<_>>()
        };
        let packages: Vec<(PathBuf, Vec<PathBuf>)> = packages
            .into_iter()
            .flatten()
            .filter_map(|package| {
                let manifest = Path::new(package.get("manifest_path")?.as_str()?);
                Some((self.real(manifest.parent()?), roots(package)))
            })
            .collect();
        let reaches_in = |(dir, roots): &&(PathBuf, Vec<PathBuf>)| {
            !dir.starts_with(&self.root) && roots.iter().any(|r| r.starts_with(&self.root))
        };
        if let Some((dir, _)) = packages.iter().find(reaches_in) {
            return Some(dir.display().to_string());
        }
        let dirs: Vec<PathBuf> = packages.into_iter().map(|(dir, _)| dir).collect();
        if dirs.iter().any(|dir| dir.starts_with(&self.root)) {
            return None;
        }
        let around = dirs.iter().filter(|dir| self.root.starts_with(dir));
        let nearest = around.max_by_key(|dir| dir.components().count())?;
        (*nearest != self.root).then(|| nearest.display().to_string())
    }

    /// The folder `dir` where links lead.
    /// Operation: canonicalisation.
    pub(super) fn real(&self, dir: &Path) -> PathBuf {
        let rebased = self.rebased(dir);
        std::fs::canonicalize(&rebased).unwrap_or(rebased)
    }

    /// The file at `path` where the analysis reads it: in its folder where
    /// links lead, the file itself not followed (the walk does not enter a
    /// linked folder and reads a linked file by its link's name; rustc finds
    /// the modules of a file beside the name it is given).
    /// Operation: canonicalisation.
    fn walked(&self, path: &Path) -> PathBuf {
        let rebased = self.rebased(path);
        match (rebased.parent(), rebased.file_name()) {
            (Some(folder), Some(name)) => self.real(folder).join(name),
            _ => rebased,
        }
    }

    /// `path` with cargo's spelling of the workspace root replaced by its
    /// canonical one.
    /// Operation: lexical rebase.
    pub(super) fn rebased(&self, path: &Path) -> PathBuf {
        let path = lexical(path);
        let rebased = self.workspace.as_ref().and_then(|(raw, canonical)| {
            let rest = path.strip_prefix(lexical(raw)).ok()?;
            Some(canonical.join(rest))
        });
        rebased.unwrap_or(path)
    }

    /// Each name the analysis gives the file at `path`: where it is
    /// `walked` (a target behind a linked folder is read in the folder the
    /// link leads to) and as written. In a run over one file, the file if it
    /// is read where `path` is. The file a link to a target leads to, and
    /// another link to it, are not that target: under their own names they
    /// would start a module tree from another folder, which cargo never
    /// builds.
    /// Operation: comparison, lexical rebase.
    pub(super) fn names(&self, path: &Path) -> Vec<String> {
        let walked = self.walked(path);
        if let Some((file, display)) = &self.file {
            let written = self.written.as_ref().unwrap_or(file);
            let same = &walked == written || &self.rebased(path) == written;
            return same.then(|| display.clone()).into_iter().collect();
        }
        let mut names: Vec<String> = self.relative(path).into_iter().collect();
        names.extend(self.relative(&walked));
        names.dedup();
        names
    }

    /// `path` as the analysis names it, if it lies under the root.
    /// Operation: lexical rebase.
    fn relative(&self, path: &Path) -> Option<String> {
        let path = self.rebased(path);
        let rest = path.strip_prefix(&self.root).ok()?;
        Some(super::super::filesystem::slashed(rest))
    }
}

/// `path` with `.` and `..` resolved as written.
/// Operation: component fold.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}
