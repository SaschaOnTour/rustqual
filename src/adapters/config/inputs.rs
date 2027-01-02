//! Reading what an analysis takes besides the sources: the SCIP indexes,
//! the crate targets `cargo metadata` gives, the coverage report.

use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;

use super::Config;
use crate::adapters::source::cargo_metadata;
use crate::adapters::source::coverage_file::CoverageFile;
use crate::adapters::source::filesystem::collect_filtered_files;
use crate::adapters::source::scip::ScipIndex;
use crate::adapters::source::scip_inputs;

impl Config {
    /// Read the SCIP indexes, if any are configured, for an analysis of `root`.
    /// Without a readable one there is none, also where there was one before.
    /// After `read_cargo`: an index without a stamp is judged by the targets
    /// cargo names.
    /// Operation: conditional read, own call in the closure.
    pub fn read_index(&mut self, root: &Path) -> Result<(), String> {
        self.index = None;
        let files = || collect_filtered_files(root, self);
        let built_from = self.cargo.as_ref().map(|cargo| cargo.built_from.as_slice());
        let read =
            |paths: &[String]| ScipIndex::read(paths, root, &files(), built_from).map(Arc::new);
        let index = match self.scip_index.as_slice() {
            [] => None,
            paths => Some(read(paths)?),
        };
        self.index = index;
        Ok(())
    }

    /// Write a stamp beside each SCIP index configured for an analysis of
    /// `root` (`--stamp-index`); the paths of the stamps.
    /// Operation: check + delegation, own call in the closure.
    pub fn stamp_index(&self, root: &Path) -> Result<Vec<String>, String> {
        let files = || collect_filtered_files(root, self);
        match self.scip_index.as_slice() {
            [] => Err("--stamp-index needs an index: --scip <INDEX> or `scip_index`".to_string()),
            paths => scip_inputs::stamp(paths, root, &files()),
        }
    }

    /// Read the crate targets of the workspace `root` is in from `cargo
    /// metadata`, as `cargo_metadata` asks; a warning where `auto` does
    /// without them, an error where `required` cannot.
    /// Operation: mode dispatch, the read delegated.
    pub fn read_cargo(&mut self, root: &Path) -> Result<Option<String>, String> {
        self.cargo = None;
        let display = crate::adapters::source::filesystem::display_path(root, root);
        let read = || cargo_metadata::read(root, Some(&display));
        let (targets, warning) = match self.cargo_metadata {
            CargoMetadata::Off => (None, None),
            CargoMetadata::Required => (Some(read()?), None),
            CargoMetadata::Auto => match read() {
                Ok(targets) => (Some(targets), None),
                Err(error) if error == cargo_metadata::NO_MANIFEST => (None, None),
                Err(error) => (
                    None,
                    Some(format!("{error}; crate targets are guessed from paths")),
                ),
            },
        };
        self.cargo = targets.map(Arc::new);
        Ok(warning)
    }

    /// Read the coverage report `test_quality.coverage_file` names, if any.
    /// Operation: option mapping, the read delegated.
    pub fn read_coverage(&mut self) {
        let read = |path: &String| Arc::new(CoverageFile::read(path));
        self.coverage = self.test_quality.coverage_file.as_ref().map(read);
    }

    /// Read it for watch mode, which reads it again on every run: from a
    /// file only (`CoverageFile::read_in_watch`).
    /// Operation: option mapping, the read delegated.
    pub fn read_coverage_in_watch(&mut self) {
        let read = |path: &String| Arc::new(CoverageFile::read_in_watch(path));
        self.coverage = self.test_quality.coverage_file.as_ref().map(read);
    }
}

/// Where the crate targets come from (`cargo_metadata`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CargoMetadata {
    /// From cargo where it answers, else from paths.
    #[default]
    Auto,
    /// From cargo, or the run stops.
    Required,
    /// From paths.
    Off,
}
