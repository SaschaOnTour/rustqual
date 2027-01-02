//! The crate targets as cargo itself decides them: `cargo metadata
//! --no-deps`, which needs no network and lists every package with its
//! targets, each with its kind and root file. What rustqual would otherwise
//! guess from paths (`src/lib.rs`, `tests/*.rs`), a `[[test]] path = …` or
//! `autotests = false` included. Also the `dead_code` level a package's
//! `[lints]` gives all its targets.

use std::path::{Component, Path, PathBuf};

mod inputs;
mod lints;
mod manifests;
mod process;

pub use inputs::{build_inputs, BuildInputs, LocalPackage};

use lints::{package_dead_code, workspace_dead_code};
use process::{failed, manifest_above, run_cargo};

/// The packages of the workspace an analysis root is in, with paths
/// relative to that root (forward slashes, `""` for the root itself).
/// Packages and targets outside the root are left out.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CargoTargets {
    pub packages: Vec<CargoPackage>,
    /// In a run over one file: its name as the analysis gives it, and its
    /// path from the folder of the nearest package holding it, which the
    /// rules of a package's folders (`tests/`) read.
    pub alone: Option<(String, String)>,
    /// In a run over a directory: the folders below it that hold a
    /// `Cargo.toml`, by their path from it. A package the path rules guess
    /// anywhere else is none (`checks/src/main.rs` beside a `[[test]]` in
    /// `checks/src/lib.rs`). `None`: not known, the guesses stand.
    pub manifest_dirs: Option<std::collections::HashSet<String>>,
    /// The workspace's manifest first, then every manifest of its packages
    /// and the root of every target they build, as cargo writes them: what
    /// an index of that workspace without a stamp is judged by, in place of
    /// the path rules (a `build.rs` in a member folder named `target`, no
    /// `tests/` where `autotests = false`).
    pub built_from: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoPackage {
    /// The directory of its `Cargo.toml`, as the analysis names it; `None`
    /// for a package outside what the analysis names, there for a target of
    /// it that is an analysed file (a sibling's `[[test]] path =
    /// "../checks/src/lib.rs"` in a run over that file).
    pub dir: Option<String>,
    pub targets: Vec<CargoTarget>,
    /// What `[lints.rust] dead_code` says, or `[workspace.lints]` through
    /// `lints.workspace = true`: `allow`, `warn`, `deny`, `forbid`, `expect`.
    pub dead_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoTarget {
    pub kind: TargetKind,
    /// The root file, as the analysis names it.
    pub root: String,
    /// The target's crate name (`my_lib` for `my-lib`).
    pub name: String,
    /// What the `[lints]` of the package declaring it say about `dead_code`:
    /// the target starts at that level, wherever its file lies.
    pub dead_code: Option<String>,
}

/// What cargo builds a target as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Lib,
    Bin,
    Test,
    Example,
    Bench,
    BuildScript,
}

/// The error of a path with no `Cargo.toml` above it.
pub const NO_MANIFEST: &str = "no Cargo.toml above the analysed path";

/// Read the targets of the workspace `root` is in: the `Cargo.toml` found
/// upwards from it, asked through cargo. `display` names a file the
/// analysis names otherwise (a run over one file: as given).
/// Integration: manifest, run, parse.
pub fn read(root: &Path, display: Option<&str>) -> Result<CargoTargets, String> {
    let manifest = manifest_above(root)?;
    let output = run_cargo(&manifest)?;
    let value: serde_json::Value = serde_json::from_slice(&output).map_err(failed)?;
    let base = base_of(&value, root, display);
    match base.package_above(&value) {
        Some(dir) => Err(format!(
            "cargo places files of the analysed directory {} by the folder of the package at {dir}, outside it; analyse the package folder",
            root.display()
        )),
        None => Ok(targets_of(&value, root, &base)),
    }
}

/// Where the analysis root is, for the workspace `value` describes.
/// Operation: JSON read, construction.
fn base_of(value: &serde_json::Value, root: &Path, display: Option<&str>) -> Base {
    let workspace = value.get("workspace_root").and_then(|v| v.as_str());
    Base::new(root, workspace.map(Path::new), display)
}

/// The packages and targets of `value` under `root`, named as the analysis
/// names its files.
/// Operation: JSON walk.
fn targets_of(value: &serde_json::Value, root: &Path, base: &Base) -> CargoTargets {
    let workspace = value
        .get("workspace_root")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);
    let packages = value.get("packages").and_then(|v| v.as_array());
    let dirs = packages.into_iter().flatten().filter_map(|package| {
        let manifest = Path::new(package.get("manifest_path")?.as_str()?);
        Some(base.rebased(manifest.parent()?))
    });
    let dirs: Vec<PathBuf> = dirs.collect();
    let placed = base.placed(&dirs);
    let alone = base.alone(&dirs);
    let workspace_lints = workspace.as_deref().and_then(workspace_dead_code);
    let packages = packages.into_iter().flatten().filter_map(|package| {
        let manifest = PathBuf::from(package.get("manifest_path")?.as_str()?);
        let dir = base.relative_dir(manifest.parent()?, placed.as_deref());
        let dead_code = package_dead_code(&manifest, workspace_lints.as_deref());
        let targets = package.get("targets").and_then(|v| v.as_array());
        let targets: Vec<CargoTarget> = targets
            .into_iter()
            .flatten()
            .flat_map(|target| target_of(target, base, dead_code.as_deref()))
            .collect();
        // A package outside what the analysis names counts for its targets
        // among the analysed files alone.
        if dir.is_none() && targets.is_empty() {
            return None;
        }
        let depth = manifest.components().count();
        let package = CargoPackage {
            dir,
            targets,
            dead_code,
        };
        Some((depth, package))
    });
    let manifest_dirs = root.is_dir().then(|| base.manifest_dirs.clone());
    CargoTargets {
        packages: nearest_lints(packages.collect()),
        alone,
        manifest_dirs,
        built_from: workspace
            .map(|w| w.join("Cargo.toml"))
            .into_iter()
            .chain(built_from(value))
            .collect(),
    }
}

/// Each manifest of `value`'s packages and each root of their targets.
/// Operation: JSON walk.
fn built_from(value: &serde_json::Value) -> Vec<PathBuf> {
    let packages = value.get("packages").and_then(|v| v.as_array());
    let files = |package: &serde_json::Value| {
        let manifest = package.get("manifest_path").and_then(|v| v.as_str());
        let targets = package.get("targets").and_then(|v| v.as_array());
        let roots = targets.into_iter().flatten();
        let roots = roots.filter_map(|t| t.get("src_path").and_then(|v| v.as_str()));
        manifest
            .into_iter()
            .chain(roots)
            .map(PathBuf::from)
            .collect::<Vec<_>>()
    };
    packages.into_iter().flatten().flat_map(files).collect()
}

/// The packages, where several hold the one file a run looks at (each then
/// has the directory `""`), with the lint level of the nearest alone: its
/// `[lints]` are the file's, or none are.
/// Operation: maximum, then map.
fn nearest_lints(packages: Vec<(usize, CargoPackage)>) -> Vec<CargoPackage> {
    let holding = packages
        .iter()
        .filter(|(_, p)| p.dir.as_deref() == Some(""));
    let nearest = holding.map(|(depth, _)| *depth).max();
    let lint_of = |(depth, mut package): (usize, CargoPackage)| {
        if package.dir.as_deref() == Some("") && Some(depth) != nearest {
            package.dead_code = None;
        }
        package
    };
    packages.into_iter().map(lint_of).collect()
}

/// One target: each kind it is built as, under each name the analysis gives
/// its root, at the lint level `dead_code` of the package declaring it.
/// Operation: JSON reads.
fn target_of(target: &serde_json::Value, base: &Base, dead_code: Option<&str>) -> Vec<CargoTarget> {
    let root = target.get("src_path").and_then(|v| v.as_str());
    let roots = root.map_or_else(Vec::new, |path| base.names(Path::new(path)));
    let name = target
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let name = name.replace('-', "_");
    let kinds = target.get("kind").and_then(|v| v.as_array());
    let kinds = kinds
        .into_iter()
        .flatten()
        .filter_map(|kind| kind_of(kind.as_str()?));
    let mut kinds: Vec<TargetKind> = kinds.collect();
    kinds.dedup();
    let target = |(root, kind): (&String, TargetKind)| CargoTarget {
        kind,
        root: root.clone(),
        name: name.clone(),
        dead_code: dead_code.map(str::to_string),
    };
    let each = roots
        .iter()
        .flat_map(|root| kinds.iter().map(move |k| (root, *k)));
    each.map(target).collect()
}

/// A cargo target kind.
/// Operation: lookup.
fn kind_of(kind: &str) -> Option<TargetKind> {
    match kind {
        "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" | "proc-macro" => Some(TargetKind::Lib),
        "bin" => Some(TargetKind::Bin),
        "test" => Some(TargetKind::Test),
        "example" => Some(TargetKind::Example),
        "bench" => Some(TargetKind::Bench),
        "custom-build" => Some(TargetKind::BuildScript),
        _ => None,
    }
}

/// Where the analysis root is, to name cargo's absolute paths by it.
struct Base {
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
    manifest_dirs: std::collections::HashSet<String>,
}

impl Base {
    /// Operation: canonicalisation.
    fn new(root: &Path, workspace: Option<&Path>, display: Option<&str>) -> Self {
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

    /// The directory `dir` as the analysis names it, if it lies under the
    /// root; in a run over one file, `""` for one that holds the file where
    /// it is `placed`.
    /// Operation: lexical rebase.
    fn relative_dir(&self, dir: &Path, placed: Option<&Path>) -> Option<String> {
        let Some(placed) = placed.filter(|_| self.file.is_some()) else {
            return self.relative(dir);
        };
        placed.starts_with(self.rebased(dir)).then(String::new)
    }

    /// In a run over one file, where it stands for the package folders
    /// `dirs`: as written, where one of them holds it so (its package is the
    /// one whose folder it is in, whatever a link makes of it), else followed
    /// through links.
    /// Operation: filter.
    fn placed(&self, dirs: &[PathBuf]) -> Option<PathBuf> {
        let (file, _) = self.file.as_ref()?;
        let held = |file: &Path| dirs.iter().any(|dir| file.starts_with(dir));
        let written = self.written.clone().filter(|written| held(written));
        Some(written.unwrap_or_else(|| file.clone()))
    }

    /// In a run over one file, its name and its path from the nearest of the
    /// package folders `dirs` that holds it where it is `placed`.
    /// Operation: filter, maximum, path arithmetic.
    fn alone(&self, dirs: &[PathBuf]) -> Option<(String, String)> {
        let (_, display) = self.file.as_ref()?;
        let placed = self.placed(dirs)?;
        let holding = dirs.iter().filter(|dir| placed.starts_with(dir));
        let nearest = holding.max_by_key(|dir| dir.components().count())?;
        let rest = placed.strip_prefix(nearest).ok()?;
        Some((display.clone(), super::filesystem::slashed(rest)))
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
    /// input. Folders and roots are compared where links lead, as the root
    /// is (a member folder `sub` linking to `physical` is the member's).
    /// Operation: filter, maximum.
    fn package_above(&self, value: &serde_json::Value) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        let real = |path: &Path| {
            let rebased = self.rebased(path);
            std::fs::canonicalize(&rebased).unwrap_or(rebased)
        };
        let packages = value.get("packages").and_then(|v| v.as_array());
        let roots = |package: &serde_json::Value| {
            let targets = package.get("targets").and_then(|v| v.as_array());
            let roots = targets.into_iter().flatten();
            let roots = roots.filter_map(|t| Some(real(Path::new(t.get("src_path")?.as_str()?))));
            roots.collect::<Vec<_>>()
        };
        let packages: Vec<(PathBuf, Vec<PathBuf>)> = packages
            .into_iter()
            .flatten()
            .filter_map(|package| {
                let manifest = Path::new(package.get("manifest_path")?.as_str()?);
                Some((real(manifest.parent()?), roots(package)))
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

    /// `path` with cargo's spelling of the workspace root replaced by its
    /// canonical one.
    /// Operation: lexical rebase.
    fn rebased(&self, path: &Path) -> PathBuf {
        let path = lexical(path);
        let rebased = self.workspace.as_ref().and_then(|(raw, canonical)| {
            let rest = path.strip_prefix(lexical(raw)).ok()?;
            Some(canonical.join(rest))
        });
        rebased.unwrap_or(path)
    }

    /// Each name the analysis gives the file at `path`: the file a target
    /// names is that target under every name it is analysed by. In a run
    /// over one file, the file if it is the one at `path`, through links;
    /// otherwise `path` under the root as written and, where a link leads
    /// elsewhere under the root, where it leads (the walk reads a linked
    /// file by its link's name and does not enter a linked folder). Another
    /// link to that file is not the target: its name would start a module
    /// tree from its own folder, which cargo never builds.
    /// Operation: canonicalisation, lexical rebase.
    fn names(&self, path: &Path) -> Vec<String> {
        let real = std::fs::canonicalize(path).ok();
        if let Some((file, display)) = &self.file {
            let same = real.as_ref() == Some(file) || &self.rebased(path) == file;
            return same.then(|| display.clone()).into_iter().collect();
        }
        let under_root = |real: PathBuf| {
            let rest = real.strip_prefix(&self.root).ok()?;
            Some(super::filesystem::slashed(rest))
        };
        let mut names: Vec<String> = self.relative(path).into_iter().collect();
        names.extend(real.and_then(under_root));
        names.dedup();
        names
    }

    /// `path` as the analysis names it, if it lies under the root.
    /// Operation: lexical rebase.
    fn relative(&self, path: &Path) -> Option<String> {
        let path = self.rebased(path);
        let rest = path.strip_prefix(&self.root).ok()?;
        Some(super::filesystem::slashed(rest))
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
