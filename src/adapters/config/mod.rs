pub mod architecture;
pub mod init;
pub mod sections;

use globset::GlobSet;
use serde::Deserialize;
use std::path::Path;
use std::sync::Arc;

use crate::adapters::source::coverage_file::CoverageFile;
use crate::adapters::source::filesystem::collect_filtered_files;
use crate::adapters::source::scip::ScipIndex;
use crate::adapters::source::scip_inputs;

pub use architecture::ArchitectureConfig;
use sections::DEFAULT_MAX_SUPPRESSION_RATIO;
pub use sections::{
    BoilerplateConfig, ComplexityConfig, CouplingConfig, DuplicatesConfig, SrpConfig,
    StructuralConfig, SuppressionConfig, TestConfig, TestsConfig, WeightsConfig,
};

/// Configuration for the rustqual analyzer.
///
/// Can be loaded from a `rustqual.toml` file in the project root.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Glob patterns for files to exclude from analysis.
    pub exclude_files: Vec<String>,

    /// Whether to treat closures as logic (strict) or ignore them (lenient).
    pub strict_closures: bool,

    /// Whether iterator adaptor chains (.map, .filter, etc.) count as logic.
    pub strict_iterator_chains: bool,

    /// Whether recursive calls are allowed (don't count as IOSP violations).
    pub allow_recursion: bool,

    /// Whether the `?` operator counts as logic (implicit control flow).
    pub strict_error_propagation: bool,

    /// Maximum ratio of suppressed functions before emitting a warning.
    pub max_suppression_ratio: f64,

    /// If true, exit with code 1 when warnings are present (e.g. suppression ratio exceeded).
    pub fail_on_warnings: bool,

    /// Complexity analysis configuration.
    pub complexity: ComplexityConfig,

    /// Duplicate / DRY detection configuration.
    pub duplicates: DuplicatesConfig,

    /// Boilerplate detection configuration.
    pub boilerplate: BoilerplateConfig,

    /// SRP (Single Responsibility) analysis configuration.
    pub srp: SrpConfig,

    /// Coupling analysis configuration.
    pub coupling: CouplingConfig,

    /// Structural binary checks configuration.
    pub structural: StructuralConfig,

    /// Test quality analysis configuration.
    pub test_quality: TestConfig,

    /// Per-test-code threshold overrides (curated checks applied to test
    /// code; unset fields inherit the production thresholds).
    pub tests: TestsConfig,

    /// Architecture-Dimension configuration (v1.0).
    pub architecture: ArchitectureConfig,

    /// Suppression-marker quality settings (e.g. too-loose pin headroom).
    pub suppression: SuppressionConfig,

    /// Quality score dimension weights.
    pub weights: WeightsConfig,

    /// SCIP indexes, as `rust-analyzer scip .` writes them, one for each build:
    /// they tell namesakes apart for the dead-code checks.
    pub scip_index: Vec<String>,

    /// The index, once it is read.
    #[serde(skip)]
    pub index: Option<Arc<ScipIndex>>,

    /// The coverage report `test_quality.coverage_file` names, once it is
    /// read: read once, so a report that arrives through a pipe is seen
    /// whole by every reader.
    #[serde(skip)]
    pub coverage: Option<Arc<CoverageFile>>,

    /// The directory or file under analysis, as given; a coverage report's
    /// paths are read against it. Empty where none was given (tests): the
    /// report's paths are then taken as they are.
    #[serde(skip)]
    pub root: std::path::PathBuf,

    /// Pre-compiled glob set for exclude_files patterns.
    #[serde(skip)]
    compiled_exclude_files: Option<GlobSet>,

    /// Pre-compiled glob set for `[tests].helper_paths`.
    #[serde(skip)]
    compiled_helper_paths: Option<GlobSet>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            exclude_files: vec![],
            strict_closures: false,
            strict_iterator_chains: false,
            allow_recursion: false,
            strict_error_propagation: false,
            max_suppression_ratio: DEFAULT_MAX_SUPPRESSION_RATIO,
            fail_on_warnings: false,
            complexity: ComplexityConfig::default(),
            duplicates: DuplicatesConfig::default(),
            boilerplate: BoilerplateConfig::default(),
            srp: SrpConfig::default(),
            coupling: CouplingConfig::default(),
            structural: StructuralConfig::default(),
            test_quality: TestConfig::default(),
            tests: TestsConfig::default(),
            architecture: ArchitectureConfig::default(),
            suppression: SuppressionConfig::default(),
            weights: WeightsConfig::default(),
            scip_index: Vec::new(),
            index: None,
            coverage: None,
            root: std::path::PathBuf::new(),
            compiled_exclude_files: None,
            compiled_helper_paths: None,
        }
    }
}

/// Build a compiled GlobSet from a list of pattern strings.
/// Operation: iterates patterns with error handling logic.
fn build_globset(patterns: &[String]) -> GlobSet {
    let mut builder = globset::GlobSetBuilder::new();
    for pattern in patterns {
        match globset::Glob::new(pattern) {
            Ok(g) => {
                builder.add(g);
            }
            Err(e) => {
                eprintln!("Warning: Invalid glob pattern '{pattern}': {e}");
            }
        }
    }
    builder
        .build()
        .unwrap_or_else(|_| globset::GlobSet::empty())
}

/// Check if a target string matches any pattern in a list.
/// Uses pre-compiled GlobSet if available, falls back to per-pattern compilation.
/// Operation: glob matching logic with no own calls.
fn match_any_pattern(patterns: &[String], compiled: &Option<GlobSet>, target: &str) -> bool {
    if let Some(ref gs) = compiled {
        return gs.is_match(target);
    }
    patterns.iter().any(|pattern| {
        if pattern.contains('*') || pattern.contains('?') || pattern.contains('[') {
            globset::Glob::new(pattern)
                .ok()
                .and_then(|g| g.compile_matcher().is_match(target).then_some(()))
                .is_some()
        } else {
            target == pattern
        }
    })
}

/// Keys that are no longer read. They never had an effect, but `--init` and the
/// documentation told people to write them, so they must not stop a run.
const RETIRED_KEYS: [&[&str]; 3] = [
    &["complexity", "include_nesting_penalty"],
    &["architecture", "call_parity", "transparent_macros"],
    &["report"],
];

/// Parse a config, and say which of its keys are retired.
/// Operation: parse, and once more without the retired keys if there are any,
/// since only the text gives an error its line.
fn parse(content: &str) -> Result<(Config, Vec<String>), toml::de::Error> {
    let mut table: toml::Table = toml::from_str(content)?;
    let mut retired = Vec::new();
    for path in RETIRED_KEYS {
        let Some((key, around)) = path.split_last() else {
            continue;
        };
        let around = around.iter().try_fold(&mut table, |table, name| {
            table.get_mut(*name).and_then(toml::Value::as_table_mut)
        });
        if around.is_some_and(|table| table.remove(*key).is_some()) {
            retired.push(path.join("."));
        }
    }
    let config = match retired.is_empty() {
        true => toml::from_str(content)?,
        false => table.try_into()?,
    };
    Ok((config, retired))
}

/// The config file name used by rustqual.
const CONFIG_FILE_NAME: &str = "rustqual.toml";

/// Walk upward from `project_root` until a `rustqual.toml` is found.
/// Operation: filesystem probe loop, no own calls.
fn find_config_file(project_root: &Path) -> Option<std::path::PathBuf> {
    let start = if project_root.is_file() {
        project_root.parent().unwrap_or(project_root)
    } else {
        project_root
    };
    let mut dir = Some(start);
    while let Some(d) = dir {
        let candidate = d.join(CONFIG_FILE_NAME);
        if candidate.exists() {
            return Some(candidate);
        }
        dir = d.parent();
    }
    None
}

impl Config {
    /// Compile glob patterns into GlobSets for fast matching.
    /// Call this after loading or constructing a Config.
    pub fn compile(&mut self) {
        self.compiled_exclude_files = Some(build_globset(&self.exclude_files));
        self.compiled_helper_paths = Some(build_globset(&self.tests.helper_paths));
    }

    /// Load a configuration from an explicit file path (no ancestor search).
    /// Operation: reads file and parses TOML; returns a descriptive error on
    /// either failure. The caller decides how to surface the error.
    pub fn load_from_file(config_path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(config_path)
            .map_err(|e| format!("Failed to read {}: {e}", config_path.display()))?;
        let parsed = |content: &str| parse(content);
        let (mut config, retired) = parsed(&content)
            .map_err(|e| format!("Failed to parse {}: {e}", config_path.display()))?;
        for key in retired {
            eprintln!(
                "Warning: `{key}` has no effect and never had one. Remove it from {}.",
                config_path.display()
            );
        }
        // An index stands where the file says, seen from the file.
        let folder = config_path.parent().unwrap_or(Path::new(""));
        for index in &mut config.scip_index {
            *index = folder.join(&*index).display().to_string();
        }
        Ok(config)
    }

    /// Try to load configuration from a `rustqual.toml` file.
    /// Searches the given path and its ancestors.
    /// Returns an error if a config file exists but cannot be parsed.
    /// Falls back to defaults if no config file is found.
    /// Integration: delegates ancestor search + file load.
    pub fn load(project_root: &Path) -> Result<Self, String> {
        find_config_file(project_root)
            .map(|p| Self::load_from_file(&p))
            .unwrap_or_else(|| Ok(Self::default()))
    }

    /// Read the SCIP indexes, if any are configured, for an analysis of `root`.
    /// Without a readable one there is none, also where there was one before.
    /// Operation: conditional read, own call in the closure.
    pub fn read_index(&mut self, root: &Path) -> Result<(), String> {
        self.index = None;
        let files = || collect_filtered_files(root, self);
        let read = |paths: &[String]| ScipIndex::read(paths, root, &files()).map(Arc::new);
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

    /// Whether a file holds test helpers (`[tests].helper_paths`).
    /// Trivial: delegates to the matcher.
    pub fn is_test_helper_file(&self, path: &str) -> bool {
        match_any_pattern(&self.tests.helper_paths, &self.compiled_helper_paths, path)
    }

    /// Check if a file path matches any exclude_files pattern.
    /// Trivial: single delegation to match_any_pattern.
    pub fn is_excluded_file(&self, path: &str) -> bool {
        match_any_pattern(&self.exclude_files, &self.compiled_exclude_files, path)
    }
}

/// Validate that quality weights sum to approximately 1.0.
/// Operation: arithmetic check with tolerance.
pub fn validate_weights(config: &Config) -> Result<(), String> {
    let w = &config.weights;
    let sum = w.iosp + w.complexity + w.dry + w.srp + w.coupling + w.test_quality + w.architecture;
    if (sum - 1.0).abs() > sections::WEIGHT_SUM_TOLERANCE {
        return Err(format!(
            "Quality weights must sum to 1.0, but sum is {sum:.4}. \
             Check [weights] in rustqual.toml."
        ));
    }
    Ok(())
}

/// Validate `[boilerplate].accepted_display_idioms` against the fixed idiom
/// vocabulary. Fail-loud by design: a typo like `"write_st"` would otherwise
/// accept nothing and report nothing — declared policy must either parse or
/// error, never silently mean something else.
/// Operation: vocabulary scan, no own calls.
pub fn validate_boilerplate(config: &Config) -> Result<(), String> {
    let unknown = config
        .boilerplate
        .accepted_display_idioms
        .iter()
        .find(|idiom| !sections::DISPLAY_IDIOM_VOCABULARY.contains(&idiom.as_str()));
    match unknown {
        Some(bad) => Err(format!(
            "[boilerplate].accepted_display_idioms contains unknown idiom '{bad}'. \
             Valid idioms: {}. Check rustqual.toml.",
            sections::DISPLAY_IDIOM_VOCABULARY.join(", ")
        )),
        None => Ok(()),
    }
}

/// Validate `[suppression]` settings. `pin_headroom` feeds the too-loose check
/// `pin > value * (1 + headroom)`, so a non-finite value (`inf`/`NaN`, both
/// accepted by TOML float parsing) would silently disable too-loose detection
/// and a negative value would make the threshold nonsensical — mirrors the
/// finite/non-negative guard on marker pins themselves.
/// Operation: range check, no own calls.
pub fn validate_suppression(config: &Config) -> Result<(), String> {
    let h = config.suppression.pin_headroom;
    if !h.is_finite() || h < 0.0 {
        return Err(format!(
            "[suppression].pin_headroom must be a finite, non-negative number, but is {h}. \
             Check rustqual.toml."
        ));
    }
    Ok(())
}

/// Validate thresholds whose out-of-range values would not fail but silently
/// switch a check off or make it meaningless.
/// Operation: range checks, no own calls.
pub fn validate_thresholds(config: &Config) -> Result<(), String> {
    let similarity = config.duplicates.similarity_threshold;
    let instability = config.coupling.max_instability;
    let nearly_full = config.srp.nearly_full;
    let checks = [
        (
            (0.0..=1.0).contains(&similarity),
            format!("[duplicates].similarity_threshold must be between 0.0 and 1.0, but is {similarity}."),
        ),
        (
            (0.0..=1.0).contains(&instability),
            format!("[coupling].max_instability must be between 0.0 and 1.0, but is {instability}."),
        ),
        (
            config.duplicates.min_statements > 0,
            "[duplicates].min_statements must be at least 1.".to_string(),
        ),
        (
            nearly_full > 0.0 && nearly_full <= 1.0,
            format!("[srp].nearly_full must be above 0.0 and at most 1.0, but is {nearly_full}."),
        ),
        (
            config.srp.file_length > 0,
            "[srp].file_length must be at least 1.".to_string(),
        ),
        (
            config.tests.file_length != Some(0),
            "[tests].file_length must be at least 1.".to_string(),
        ),
    ];
    match checks.into_iter().find(|(valid, _)| !valid) {
        Some((_, message)) => Err(format!("{message} Check rustqual.toml.")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
