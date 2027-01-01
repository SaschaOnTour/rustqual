//! What cargo reads to build a workspace, as far as a stamp of an index made
//! from it has to cover: the manifests of its packages and their build
//! scripts, where it puts what it builds, and its packages by name and
//! version, to tell them from the local packages outside it.

use super::process::{failed, manifest_above, run_cargo};
use std::path::{Path, PathBuf};

/// The workspace around a folder, as cargo describes it; paths as cargo
/// gives them.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildInputs {
    pub workspace_root: PathBuf,
    pub target_directory: PathBuf,
    pub packages: Vec<LocalPackage>,
}

/// A package of the workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalPackage {
    pub name: String,
    pub version: String,
    pub manifest: PathBuf,
    /// The roots of its `custom-build` targets: `build.rs`.
    pub build_scripts: Vec<PathBuf>,
}

/// The workspace `folder` belongs to, through the `Cargo.toml` at or above
/// it.
/// Integration: manifest, run, parse.
pub fn build_inputs(folder: &Path) -> Result<BuildInputs, String> {
    let manifest = manifest_above(folder)?;
    let output = run_cargo(&manifest)?;
    let value: serde_json::Value = serde_json::from_slice(&output).map_err(failed)?;
    inputs_of(&value).ok_or_else(|| failed("no workspace root or target directory"))
}

/// The inputs `value`, cargo's answer, names.
/// Operation: JSON walk.
fn inputs_of(value: &serde_json::Value) -> Option<BuildInputs> {
    let path = |value: &serde_json::Value, key: &str| {
        value.get(key).and_then(|v| v.as_str()).map(PathBuf::from)
    };
    let text = |value: &serde_json::Value, key: &str| {
        value.get(key).and_then(|v| v.as_str()).map(str::to_string)
    };
    let is_build_script = |target: &&serde_json::Value| {
        let kinds = target.get("kind").and_then(|v| v.as_array());
        kinds.is_some_and(|kinds| kinds.iter().any(|k| k.as_str() == Some("custom-build")))
    };
    let package = |package: &serde_json::Value| {
        let targets = package.get("targets").and_then(|v| v.as_array());
        let scripts = targets.into_iter().flatten().filter(is_build_script);
        Some(LocalPackage {
            name: text(package, "name")?,
            version: text(package, "version")?,
            manifest: path(package, "manifest_path")?,
            build_scripts: scripts.filter_map(|t| path(t, "src_path")).collect(),
        })
    };
    let packages = value.get("packages").and_then(|v| v.as_array());
    Some(BuildInputs {
        workspace_root: path(value, "workspace_root")?,
        target_directory: path(value, "target_directory")?,
        packages: packages.into_iter().flatten().filter_map(package).collect(),
    })
}
