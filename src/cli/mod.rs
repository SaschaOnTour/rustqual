pub(crate) mod explain;
pub(crate) mod handlers;

use std::path::PathBuf;

use clap::Parser;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum OutputFormat {
    #[default]
    Text,
    Json,
    Github,
    Dot,
    Sarif,
    Html,
    Ai,
    AiJson,
}

/// Every format by the name `--format` takes: the one list the parser and
/// its error message read, so no format can be missing from either.
const FORMATS: [(&str, OutputFormat); 8] = [
    ("text", OutputFormat::Text),
    ("json", OutputFormat::Json),
    ("github", OutputFormat::Github),
    ("dot", OutputFormat::Dot),
    ("sarif", OutputFormat::Sarif),
    ("html", OutputFormat::Html),
    ("ai", OutputFormat::Ai),
    ("ai-json", OutputFormat::AiJson),
];

impl std::str::FromStr for OutputFormat {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let wanted = s.to_lowercase();
        let found = FORMATS.iter().find(|(name, _)| *name == wanted);
        found.map(|(_, format)| format.clone()).ok_or_else(|| {
            let names: Vec<&str> = FORMATS.iter().map(|(name, _)| *name).collect();
            format!("Unknown format: {s}. Expected: {}", names.join(", "))
        })
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "rustqual",
    about = "Structural quality analyzer for Rust — seven dimensions: IOSP, Complexity, DRY, SRP, Coupling, Test Quality, Architecture (with adapter call-parity).",
    version
)]
pub(crate) struct Cli {
    /// Path to analyze (file or directory). Defaults to current directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// Show all functions, not just findings.
    #[arg(short, long)]
    pub verbose: bool,

    /// Show only findings with file:line locations (one per line).
    #[arg(long)]
    pub findings: bool,

    /// Output results as JSON (for CI integration).
    #[arg(long)]
    pub json: bool,

    /// Output format: text (default), json, github, dot, sarif, html, ai, ai-json.
    #[arg(long, value_name = "FORMAT")]
    pub format: Option<OutputFormat>,

    /// Path to config file. Defaults to `rustqual.toml` in the target directory.
    #[arg(short, long)]
    pub config: Option<PathBuf>,

    /// Treat closures as logic (stricter analysis).
    #[arg(long)]
    pub strict_closures: bool,

    /// Treat iterator chains (.map, .filter, ...) as logic.
    #[arg(long)]
    pub strict_iterators: bool,

    /// Allow recursive calls (don't count as violations).
    #[arg(long)]
    pub allow_recursion: bool,

    /// Count ? operator as logic (implicit control flow).
    #[arg(long)]
    pub strict_error_propagation: bool,

    /// Do not exit with code 1 on quality findings (useful for local exploration).
    #[arg(long)]
    pub no_fail: bool,

    /// Treat warnings (e.g. suppression ratio exceeded) as errors (exit code 1).
    #[arg(long)]
    pub fail_on_warnings: bool,

    /// Generate a default rustqual.toml configuration file.
    #[arg(long)]
    pub init: bool,

    /// Generate shell completions for the given shell.
    #[arg(long, value_name = "SHELL")]
    pub completions: Option<clap_complete::Shell>,

    /// Save current analysis results as a baseline for future comparison.
    #[arg(long, value_name = "FILE")]
    pub save_baseline: Option<PathBuf>,

    /// Compare current results against a previously saved baseline.
    #[arg(long, value_name = "FILE")]
    pub compare: Option<PathBuf>,

    /// Return exit code 1 only if the quality score regressed compared to baseline.
    #[arg(long)]
    pub fail_on_regression: bool,

    /// Watch for file changes and re-analyze continuously.
    #[arg(long)]
    pub watch: bool,

    /// Show refactoring suggestions for IOSP violations.
    #[arg(long)]
    pub suggestions: bool,

    /// Minimum quality score (0–100). Exit code 1 if below threshold.
    #[arg(long, value_name = "SCORE")]
    pub min_quality_score: Option<f64>,

    /// Sort IOSP violations by refactoring effort (highest first).
    #[arg(long)]
    pub sort_by_effort: bool,

    /// Path to a coverage report for test quality analysis (TQ-004, TQ-005):
    /// `llvm-cov`'s JSON export (`cargo llvm-cov --json`). LCOV is not read.
    #[arg(long, value_name = "FILE")]
    pub coverage: Option<PathBuf>,

    /// Path to a SCIP index (`rust-analyzer scip . --output index.scip`). Tells
    /// items of the same name apart for DRY-002, DRY-006 and stale markers. May
    /// be given several times, with an index for each target or feature set.
    #[arg(long, value_name = "INDEX")]
    pub scip: Vec<PathBuf>,

    /// Where the crate targets come from: `auto` asks `cargo metadata`
    /// where a `Cargo.toml` is above the path and guesses them from paths
    /// where it cannot answer, `required` stops then, `off` always guesses.
    /// Overrides `cargo_metadata` in the config.
    #[arg(long, value_name = "MODE", value_parser = ["auto", "required", "off"])]
    pub cargo_metadata: Option<String>,

    /// Write a stamp beside each SCIP index (`<INDEX>.stamp`) of what it was
    /// made from, by content, and exit. An index restored from a CI cache is
    /// older than a fresh checkout by its time; with the stamp it is used as
    /// long as that code did not change. Refused for an index older than its
    /// code.
    #[arg(long)]
    pub stamp_index: bool,

    /// Explain one thing: a rule id ("BP-009" prints its rule card), "allow"
    /// (the qual:allow suppression guide), or a .rs file (architecture-rule
    /// classification for that file).
    #[arg(long, value_name = "RULE-ID|allow|FILE")]
    pub explain: Option<PathBuf>,
}
