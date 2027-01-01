//! The crate targets as cargo itself decides them: `cargo metadata
//! --no-deps`, which needs no network and lists every package with its
//! targets, each with its kind and root file. What rustqual would otherwise
//! guess from paths (`src/lib.rs`, `tests/*.rs`), a `[[test]] path = …` or
//! `autotests = false` included. Also the `dead_code` level a package's
//! `[lints]` gives all its targets.

use std::path::{Component, Path, PathBuf};

mod inputs;
mod lints;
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct CargoPackage {
    /// The directory of its `Cargo.toml`.
    pub dir: String,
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
    match base_of(&value, root, display).package_above(&value) {
        Some(dir) => Err(format!(
            "cargo places files of the analysed directory {} by the folder of the package at {dir}, outside it; analyse the package folder",
            root.display()
        )),
        None => Ok(targets_of(&value, root, display)),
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
fn targets_of(value: &serde_json::Value, root: &Path, display: Option<&str>) -> CargoTargets {
    let workspace = value
        .get("workspace_root")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);
    let base = Base::new(root, workspace.as_deref(), display);
    let packages = value.get("packages").and_then(|v| v.as_array());
    let dirs = packages.into_iter().flatten().filter_map(|package| {
        let manifest = Path::new(package.get("manifest_path")?.as_str()?);
        Some(base.rebased(manifest.parent()?))
    });
    let alone = base.alone(dirs.collect());
    let workspace_lints = workspace.as_deref().and_then(workspace_dead_code);
    let packages = packages.into_iter().flatten().filter_map(|package| {
        let manifest = PathBuf::from(package.get("manifest_path")?.as_str()?);
        let dir = base.relative_dir(manifest.parent()?)?;
        let targets = package.get("targets").and_then(|v| v.as_array());
        let targets = targets
            .into_iter()
            .flatten()
            .flat_map(|target| target_of(target, &base));
        let dead_code = package_dead_code(&manifest, workspace_lints.as_deref());
        let depth = manifest.components().count();
        let package = CargoPackage {
            dir,
            targets: targets.collect(),
            dead_code,
        };
        Some((depth, package))
    });
    CargoTargets {
        packages: nearest_lints(packages.collect()),
        alone,
    }
}

/// The packages, where several hold the one file a run looks at (each then
/// has the directory `""`), with the lint level of the nearest alone: its
/// `[lints]` are the file's, or none are.
/// Operation: maximum, then map.
fn nearest_lints(packages: Vec<(usize, CargoPackage)>) -> Vec<CargoPackage> {
    let holding = packages.iter().filter(|(_, p)| p.dir.is_empty());
    let nearest = holding.map(|(depth, _)| *depth).max();
    let lint_of = |(depth, mut package): (usize, CargoPackage)| {
        if package.dir.is_empty() && Some(depth) != nearest {
            package.dead_code = None;
        }
        package
    };
    packages.into_iter().map(lint_of).collect()
}

/// One target: each kind it is built as, with its root under the analysis
/// root.
/// Operation: JSON reads.
fn target_of(target: &serde_json::Value, base: &Base) -> Vec<CargoTarget> {
    let root = target.get("src_path").and_then(|v| v.as_str());
    let Some(root) = root.and_then(|path| base.relative(Path::new(path))) else {
        return Vec::new();
    };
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
    let target = |kind| CargoTarget {
        kind,
        root: root.clone(),
        name: name.clone(),
    };
    kinds.into_iter().map(target).collect()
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
        Self {
            root: root_canon,
            workspace,
            written: file.as_ref().and_then(|_| in_folder()),
            file,
        }
    }

    /// The directory `dir` as the analysis names it, if it lies under the
    /// root; in a run over one file, `""` for one that holds the file.
    /// Operation: lexical rebase.
    fn relative_dir(&self, dir: &Path) -> Option<String> {
        let Some((file, _)) = &self.file else {
            return self.relative(dir);
        };
        let dir = self.rebased(dir);
        file.starts_with(&dir).then(String::new)
    }

    /// In a run over one file, its name and its path from the nearest of the
    /// package folders `dirs` that holds it: as written, where a package
    /// holds it so, else followed through links.
    /// Operation: filter, maximum, path arithmetic.
    fn alone(&self, dirs: Vec<PathBuf>) -> Option<(String, String)> {
        let (file, display) = self.file.as_ref()?;
        let within = |file: &Path| {
            let holding = dirs.iter().filter(|dir| file.starts_with(dir));
            let nearest = holding.max_by_key(|dir| dir.components().count())?;
            let rest = file.strip_prefix(nearest).ok()?;
            Some(super::filesystem::slashed(rest))
        };
        let written = self.written.as_deref().and_then(within);
        let rest = written.or_else(|| within(file))?;
        Some((display.clone(), rest))
    }

    /// In a run over a directory, the folder of a package outside it whose
    /// files cargo places there: one with a target in the directory, or, where
    /// the directory holds no package, the package nearest around it. Its
    /// targets, modules and lint level go by its folder, which no name the
    /// analysis gives reaches. A directory holding members alone (`crates/`
    /// of a workspace whose root is a package too) is theirs.
    /// Operation: filter, maximum.
    fn package_above(&self, value: &serde_json::Value) -> Option<String> {
        if self.file.is_some() {
            return None;
        }
        let packages = value.get("packages").and_then(|v| v.as_array());
        let roots = |package: &serde_json::Value| {
            let targets = package.get("targets").and_then(|v| v.as_array());
            let roots = targets.into_iter().flatten();
            let roots =
                roots.filter_map(|t| Some(self.rebased(Path::new(t.get("src_path")?.as_str()?))));
            roots.collect::<Vec<_>>()
        };
        let packages: Vec<(PathBuf, Vec<PathBuf>)> = packages
            .into_iter()
            .flatten()
            .filter_map(|package| {
                let manifest = Path::new(package.get("manifest_path")?.as_str()?);
                Some((self.rebased(manifest.parent()?), roots(package)))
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
        let around = dirs.into_iter().filter(|dir| self.root.starts_with(dir));
        let nearest = around.max_by_key(|dir| dir.components().count())?;
        (nearest != self.root).then(|| nearest.display().to_string())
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

    /// `path` as the analysis names it, if it lies under the root.
    /// Operation: lexical rebase.
    fn relative(&self, path: &Path) -> Option<String> {
        let path = self.rebased(path);
        if let Some((file, display)) = &self.file {
            return (&path == file).then(|| display.clone());
        }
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
