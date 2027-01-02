use serde::Deserialize;

// ── Default constants (configurable thresholds) ─────────────────────────

pub const DEFAULT_MAX_SUPPRESSION_RATIO: f64 = 0.05;

/// How far above the actual metric value a `allow(dim, target=N)` pin may
/// sit before it is reported as a too-loose orphan. 0.10 = the pin may be
/// at most 10% above the value it covers; beyond that, tighten it to ~value.
pub const DEFAULT_PIN_HEADROOM: f64 = 0.10;

// Complexity
pub const DEFAULT_COMPLEXITY_ENABLED: bool = true;
pub const DEFAULT_MAX_COGNITIVE: usize = 15;
pub const DEFAULT_MAX_CYCLOMATIC: usize = 10;
pub const DEFAULT_MAX_NESTING_DEPTH: usize = 4;
pub const DEFAULT_MAX_FUNCTION_LINES: usize = 60;
pub const DEFAULT_DETECT_MAGIC_NUMBERS: bool = true;
pub const DEFAULT_DETECT_UNSAFE: bool = true;
pub const DEFAULT_DETECT_ERROR_HANDLING: bool = true;
pub const DEFAULT_ALLOW_EXPECT: bool = false;

// DRY / Duplicates
pub const DEFAULT_DUPLICATES_ENABLED: bool = true;
pub const DEFAULT_DETECT_WILDCARD_IMPORTS: bool = true;
pub const DEFAULT_DETECT_REPEATED_MATCHES: bool = true;
pub const DEFAULT_SIMILARITY_THRESHOLD: f64 = 0.85;
pub const DEFAULT_MIN_TOKENS: usize = 30;
pub const DEFAULT_MIN_LINES: usize = 5;
pub const DEFAULT_MIN_STATEMENTS: usize = 3;
pub const DEFAULT_DETECT_DEAD_CODE: bool = true;
pub const DEFAULT_DETECT_DEAD_TYPES: bool = true;
pub const DEFAULT_DETECT_UNREAD_FIELDS: bool = true;

// Boilerplate
pub const DEFAULT_BOILERPLATE_ENABLED: bool = true;

// SRP
pub const DEFAULT_SRP_ENABLED: bool = true;
pub const DEFAULT_SRP_SMELL_THRESHOLD: f64 = 0.6;
pub const DEFAULT_SRP_MAX_FIELDS: usize = 12;
pub const DEFAULT_SRP_MAX_METHODS: usize = 20;
pub const DEFAULT_SRP_MAX_FAN_OUT: usize = 10;
pub const DEFAULT_SRP_LCOM4_THRESHOLD: usize = 2;
/// Highest production line count a file may have before SRP_MODULE fires.
/// A single threshold (no baseline/ceiling ramp): a file is flagged when
/// its production lines strictly exceed this value.
pub const DEFAULT_SRP_FILE_LENGTH: usize = 300;
/// The share of `file_length` from which a file is nearly full.
pub const DEFAULT_SRP_NEARLY_FULL: f64 = 0.9;
/// Weights of the SRP-001 smell score: fields, methods, fan-out, LCOM4.
pub const DEFAULT_SRP_WEIGHTS: [f64; 4] = [0.4, 0.25, 0.15, 0.2];
/// Module names without a topic, alone or numbered.
pub const DEFAULT_SRP_TOPICLESS_NAMES: &[&str] = &[
    "misc", "helpers", "helper", "utils", "util", "common", "stuff", "other", "others", "extra",
    "extras",
];
/// Words without a topic only when numbered.
pub const DEFAULT_SRP_SPLIT_NAMES: &[&str] = &["part", "phase", "step", "half", "piece", "chunk"];

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| w.to_string()).collect()
}
// Highest cluster count that still passes. A file with more than
// this many independent function clusters is flagged as having
// multiple responsibilities. Default `2` means 3+ clusters trigger
// the warning — preserving the historical threshold now that the
// comparison uses strict `>` consistent with other `max_*` fields.
pub const DEFAULT_SRP_MAX_INDEPENDENT_CLUSTERS: usize = 2;
pub const DEFAULT_SRP_MIN_CLUSTER_STATEMENTS: usize = 5;
pub const DEFAULT_SRP_MAX_PARAMETERS: usize = 5;

// Coupling
pub const DEFAULT_COUPLING_ENABLED: bool = true;
pub const DEFAULT_CHECK_SDP: bool = true;
pub const DEFAULT_MAX_INSTABILITY: f64 = 0.8;
pub const DEFAULT_MAX_FAN_IN: usize = 15;
pub const DEFAULT_MAX_FAN_OUT_COUPLING: usize = 12;

// Structural (binary checks)
pub const DEFAULT_STRUCTURAL_ENABLED: bool = true;

// Test Quality
pub const DEFAULT_TEST_ENABLED: bool = true;

// Quality weights: [IOSP, Complexity, DRY, SRP, Coupling, TestQuality, Architecture]
pub const DEFAULT_QUALITY_WEIGHTS: [f64; 7] = [0.22, 0.18, 0.13, 0.18, 0.09, 0.10, 0.10];

/// Maximum acceptable deviation from 1.0 for weight sum validation.
pub const WEIGHT_SUM_TOLERANCE: f64 = 0.001;

// ── Sub-config structs ──────────────────────────────────────────────────

/// Configuration for complexity analysis.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct ComplexityConfig {
    pub enabled: bool,
    pub max_cognitive: usize,
    pub max_cyclomatic: usize,
    pub max_nesting_depth: usize,
    pub max_function_lines: usize,
    pub detect_magic_numbers: bool,
    pub detect_unsafe: bool,
    pub detect_error_handling: bool,
    pub allow_expect: bool,
    pub allowed_magic_numbers: Vec<String>,
}

impl Default for ComplexityConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_COMPLEXITY_ENABLED,
            max_cognitive: DEFAULT_MAX_COGNITIVE,
            max_cyclomatic: DEFAULT_MAX_CYCLOMATIC,
            max_nesting_depth: DEFAULT_MAX_NESTING_DEPTH,
            max_function_lines: DEFAULT_MAX_FUNCTION_LINES,
            detect_magic_numbers: DEFAULT_DETECT_MAGIC_NUMBERS,
            detect_unsafe: DEFAULT_DETECT_UNSAFE,
            detect_error_handling: DEFAULT_DETECT_ERROR_HANDLING,
            allow_expect: DEFAULT_ALLOW_EXPECT,
            allowed_magic_numbers: vec![
                "0".into(),
                "1".into(),
                "-1".into(),
                "2".into(),
                "0.0".into(),
                "1.0".into(),
            ],
        }
    }
}

/// Configuration for duplicate / DRY detection.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct DuplicatesConfig {
    pub enabled: bool,
    pub similarity_threshold: f64,
    pub min_tokens: usize,
    pub min_lines: usize,
    pub min_statements: usize,
    pub ignore_trait_impls: bool,
    pub detect_dead_code: bool,
    /// DRY-006: report types and constants nothing refers to.
    pub detect_dead_types: bool,
    /// DRY-007: report fields that are filled and never read.
    pub detect_unread_fields: bool,
    pub detect_wildcard_imports: bool,
    pub detect_repeated_matches: bool,
}

impl Default for DuplicatesConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_DUPLICATES_ENABLED,
            similarity_threshold: DEFAULT_SIMILARITY_THRESHOLD,
            min_tokens: DEFAULT_MIN_TOKENS,
            min_lines: DEFAULT_MIN_LINES,
            min_statements: DEFAULT_MIN_STATEMENTS,
            ignore_trait_impls: true,
            detect_dead_code: DEFAULT_DETECT_DEAD_CODE,
            detect_dead_types: DEFAULT_DETECT_DEAD_TYPES,
            detect_unread_fields: DEFAULT_DETECT_UNREAD_FIELDS,
            detect_wildcard_imports: DEFAULT_DETECT_WILDCARD_IMPORTS,
            detect_repeated_matches: DEFAULT_DETECT_REPEATED_MATCHES,
        }
    }
}

/// The fixed vocabulary for `[boilerplate].accepted_display_idioms` — the
/// trivial-Display forms a project may declare as its house idiom (BP-002
/// then treats them as policy, not boilerplate). Validation is fail-loud:
/// an entry outside this list is a config error, never a silent no-op.
pub const DISPLAY_IDIOM_VOCABULARY: &[&str] =
    &["write_str", "write_char", "write_macro", "delegation"];

/// Configuration for boilerplate detection.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct BoilerplateConfig {
    pub enabled: bool,
    pub patterns: Vec<String>,
    pub suggest_crates: bool,
    /// Trivial-Display forms declared as the project's house idiom; BP-002
    /// does not flag an fmt body whose every write op is an accepted idiom.
    /// Entries must come from [`DISPLAY_IDIOM_VOCABULARY`].
    pub accepted_display_idioms: Vec<String>,
}

impl Default for BoilerplateConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_BOILERPLATE_ENABLED,
            patterns: vec![],
            suggest_crates: true,
            accepted_display_idioms: vec![],
        }
    }
}

/// Configuration for SRP (Single Responsibility Principle) analysis.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct SrpConfig {
    pub enabled: bool,
    pub smell_threshold: f64,
    pub max_fields: usize,
    pub max_methods: usize,
    pub max_fan_out: usize,
    pub lcom4_threshold: usize,
    pub weights: [f64; 4],
    pub file_length: usize,
    /// The share of its length limit from which a file is nearly full: a
    /// note, not a finding, that new code belongs in a file of its own.
    pub nearly_full: f64,
    /// Module names that say nothing about their content, alone or
    /// numbered (`utils`, `utils2`, `misc_b`): SRP-004.
    pub topicless_names: Vec<String>,
    /// Words that say nothing only with a number or a letter (`part2`,
    /// `phase_1`, `part_a`), since alone they may name a topic.
    pub split_names: Vec<String>,
    pub max_independent_clusters: usize,
    pub min_cluster_statements: usize,
    pub max_parameters: usize,
}

impl Default for SrpConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_SRP_ENABLED,
            smell_threshold: DEFAULT_SRP_SMELL_THRESHOLD,
            max_fields: DEFAULT_SRP_MAX_FIELDS,
            max_methods: DEFAULT_SRP_MAX_METHODS,
            max_fan_out: DEFAULT_SRP_MAX_FAN_OUT,
            lcom4_threshold: DEFAULT_SRP_LCOM4_THRESHOLD,
            weights: DEFAULT_SRP_WEIGHTS,
            file_length: DEFAULT_SRP_FILE_LENGTH,
            nearly_full: DEFAULT_SRP_NEARLY_FULL,
            topicless_names: words(DEFAULT_SRP_TOPICLESS_NAMES),
            split_names: words(DEFAULT_SRP_SPLIT_NAMES),
            max_independent_clusters: DEFAULT_SRP_MAX_INDEPENDENT_CLUSTERS,
            min_cluster_statements: DEFAULT_SRP_MIN_CLUSTER_STATEMENTS,
            max_parameters: DEFAULT_SRP_MAX_PARAMETERS,
        }
    }
}

/// Per-test-code threshold overrides, and where test helpers live.
///
/// rustqual applies a curated subset of checks to test code — DRY-001/003/005
/// (duplicate fns / fragments / repeated matches; `min_tokens` below applies to
/// the first two), DRY-002/006/007 (dead functions, types and fields: a test
/// entry point is a root, what nothing uses is dead, and nothing in test code
/// is "only used by tests"), LONG_FN (function length),
/// and SRP file-length (SRP_MODULE). The god-struct check (SRP-001) also fires
/// on test structs — a god-fixture is a real smell — but at production
/// thresholds, with no separate test knob (`// qual:allow(srp, god_struct)`
/// covers the rare legitimate fixture). The remaining checks stay test-exempt:
/// ERROR_HANDLING, MAGIC_NUMBER, IOSP, DRY-004 wildcard imports, Coupling,
/// all Structural detectors, and the SRP *module*-cohesion (independent-cluster)
/// check — a test file's independent `#[test]` fns are its purpose, not a smell.
/// **This split is fixed — only the thresholds below are configurable.**
///
/// Each field overrides the matching production threshold *for test code
/// only*. The default is `None`, meaning the production value is inherited —
/// so out of the box test code is judged by the same limits as production.
/// Field names mirror the production sections (`[complexity]`, `[srp]`).
#[derive(Debug, Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
pub struct TestsConfig {
    /// Overrides `[complexity].max_function_lines` for test fns (LONG_FN).
    pub max_function_lines: Option<usize>,
    /// Overrides `[srp].file_length` for test files (SRP_MODULE).
    pub file_length: Option<usize>,
    /// Overrides `[duplicates].min_tokens` for test fns (DRY-001 duplicates
    /// and DRY-003 fragments).
    pub min_tokens: Option<usize>,
    /// Globs of production code that exists for the tests: a crate of test
    /// fixtures, a `testing` module. Checked like production code in every
    /// dimension; its items behave as if marked `// qual:test_helper` (no
    /// test-only and no untested finding, a helper nothing uses is still
    /// dead), and what it uses counts as used by tests, so production code
    /// only a helper uses is reported test-only.
    pub helper_paths: Vec<String>,
}

/// Configuration for suppression-marker quality checks.
///
/// Today this holds a single knob, `pin_headroom`: a metric pin
/// `// qual:allow(dim, target=N)` is reported as a too-loose orphan when
/// `N` exceeds the actual value it covers by more than this fraction. A pin
/// at or below `value × (1 + pin_headroom)` is accepted; above it, the
/// author is told to tighten the pin to ~value or remove it. This keeps
/// pins honest — a pin parked far above the real metric silently absorbs
/// future regressions up to its ceiling.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct SuppressionConfig {
    /// Maximum fraction a metric pin may exceed the value it covers
    /// before being flagged too-loose. Default `0.10` (10%).
    pub pin_headroom: f64,
}

impl Default for SuppressionConfig {
    fn default() -> Self {
        Self {
            pin_headroom: DEFAULT_PIN_HEADROOM,
        }
    }
}

/// Configuration for coupling analysis.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct CouplingConfig {
    pub enabled: bool,
    pub max_instability: f64,
    pub max_fan_in: usize,
    pub max_fan_out: usize,
    pub check_sdp: bool,
}

impl Default for CouplingConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_COUPLING_ENABLED,
            max_instability: DEFAULT_MAX_INSTABILITY,
            max_fan_in: DEFAULT_MAX_FAN_IN,
            max_fan_out: DEFAULT_MAX_FAN_OUT_COUPLING,
            check_sdp: DEFAULT_CHECK_SDP,
        }
    }
}

/// Configuration for structural binary checks.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct StructuralConfig {
    pub enabled: bool,
    pub check_btc: bool,
    pub check_slm: bool,
    pub check_nms: bool,
    pub check_oi: bool,
    pub check_sit: bool,
    pub check_deh: bool,
    pub check_iet: bool,
}

impl Default for StructuralConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_STRUCTURAL_ENABLED,
            check_btc: true,
            check_slm: true,
            check_nms: true,
            check_oi: true,
            check_sit: true,
            check_deh: true,
            check_iet: true,
        }
    }
}

/// Configuration for test quality analysis.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct TestConfig {
    pub enabled: bool,
    /// Optional path to a coverage report (`llvm-cov`'s JSON export,
    /// `cargo llvm-cov --json`) for TQ-004/TQ-005 checks.
    pub coverage_file: Option<String>,
    /// Extra macro names (beyond `assert*`) to recognize as assertions in TQ-001.
    pub extra_assertion_macros: Vec<String>,
}

impl Default for TestConfig {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_TEST_ENABLED,
            coverage_file: None,
            extra_assertion_macros: vec![],
        }
    }
}

/// Configuration for quality score dimension weights.
#[derive(Debug, Deserialize, Clone)]
#[serde(default, deny_unknown_fields)]
pub struct WeightsConfig {
    pub iosp: f64,
    pub complexity: f64,
    pub dry: f64,
    pub srp: f64,
    pub coupling: f64,
    pub test_quality: f64,
    pub architecture: f64,
}

impl WeightsConfig {
    /// Convert weights to an array in the standard dimension order.
    /// Operation: trivial field access.
    pub fn as_array(&self) -> [f64; 7] {
        [
            self.iosp,
            self.complexity,
            self.dry,
            self.srp,
            self.coupling,
            self.test_quality,
            self.architecture,
        ]
    }
}

impl Default for WeightsConfig {
    fn default() -> Self {
        let [iosp, complexity, dry, srp, coupling, test_quality, architecture] =
            DEFAULT_QUALITY_WEIGHTS;
        Self {
            iosp,
            complexity,
            dry,
            srp,
            coupling,
            test_quality,
            architecture,
        }
    }
}
