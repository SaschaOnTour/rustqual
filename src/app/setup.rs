//! Use-case: load, compile, and finalise a `Config` from CLI input.
//!
//! `setup_config` is the orchestrator the composition root calls right
//! after CLI parsing. It loads the file (explicit path or auto-discovered),
//! pre-compiles globs, folds CLI overrides into the struct, runs the
//! cross-field validation, checks the coverage report and reads the SCIP
//! index if there are any. All errors are translated into the caller's
//! preferred exit-code shape (`Result<_, i32>`).

use crate::cli::Cli;
use crate::config::{self, Config};
use std::path::Path;

/// Load, compile, and apply CLI overrides to config.
/// Integration: delegates to load, compile, override, validate helpers.
pub(crate) fn setup_config(cli: &Cli) -> Result<Config, i32> {
    let mut config = load_config(cli)?;
    config.compile();
    apply_cli_overrides(&mut config, cli);
    validate_config(&config)?;
    check_coverage_report(&config, cli)?;
    config.read_index(&cli.path).map_err(report_config_error)?;
    config.root = cli.path.clone();
    Ok(config)
}

/// `config` with the index as it is now. Watch mode runs for as long as the code
/// changes, and the index is judged by its age.
/// Operation: clone and read, errors are only reported.
pub(crate) fn with_current_index(config: &Config, path: &Path) -> Config {
    let mut config = config.clone();
    let read = |config: &mut Config| config.read_index(path);
    if let Err(error) = read(&mut config) {
        eprintln!("Warning: {error}");
    }
    config
}

/// Load configuration from CLI args or auto-discovery.
/// Integration: delegates to load_explicit_config or load_auto_config.
fn load_config(cli: &Cli) -> Result<Config, i32> {
    cli.config
        .as_ref()
        .map(|p| load_explicit_config(p))
        .unwrap_or_else(|| load_auto_config(&cli.path))
}

/// Print `Error: {e}` on stderr and map to exit code 2.
/// Operation: I/O + value, no own calls.
fn report_config_error<E: std::fmt::Display>(e: E) -> i32 {
    eprintln!("Error: {e}");
    2
}

/// Load config from an explicit config file path.
/// Trivial: single delegation to load_from_file.
fn load_explicit_config(config_path: &Path) -> Result<Config, i32> {
    Config::load_from_file(config_path).map_err(report_config_error)
}

/// Load config via auto-discovery from the project path.
/// Trivial: single delegation to load.
fn load_auto_config(path: &Path) -> Result<Config, i32> {
    Config::load(path).map_err(report_config_error)
}

/// Validate config invariants (weight sum, suppression headroom, boilerplate
/// idiom vocabulary, threshold ranges). Integration: delegates to the per-section validators.
fn validate_config(config: &Config) -> Result<(), i32> {
    config::validate_weights(config)
        .and_then(|()| config::validate_suppression(config))
        .and_then(|()| config::validate_boilerplate(config))
        .and_then(|()| config::validate_thresholds(config))
        .map_err(report_config_error)
}

/// A coverage report that was asked for and is no JSON export (LCOV, which
/// is no longer read) stops the run, as an index does; `--explain` reads no
/// report and is not stopped by one.
/// Operation: a mode test, the check delegated in a closure.
fn check_coverage_report(config: &Config, cli: &Cli) -> Result<(), i32> {
    use crate::adapters::analyzers::tq::llvm_json::check_export;
    let check = |path: &String| check_export(Path::new(path));
    let read = config.test_quality.coverage_file.iter();
    let mut analysed = read.filter(|_| cli.explain.is_none());
    analysed.try_for_each(check).map_err(report_config_error)
}

/// Apply CLI flag overrides to config.
/// Operation: conditional logic on CLI flags.
pub(crate) fn apply_cli_overrides(config: &mut Config, cli: &Cli) {
    if cli.strict_closures {
        config.strict_closures = true;
    }
    if cli.strict_iterators {
        config.strict_iterator_chains = true;
    }
    if cli.allow_recursion {
        config.allow_recursion = true;
    }
    if cli.strict_error_propagation {
        config.strict_error_propagation = true;
    }
    if cli.fail_on_warnings {
        config.fail_on_warnings = true;
    }
    if let Some(ref coverage) = cli.coverage {
        config.test_quality.coverage_file = Some(coverage.display().to_string());
    }
    if !cli.scip.is_empty() {
        let paths = cli.scip.iter().map(|path| path.display().to_string());
        config.scip_index = paths.collect();
    }
}
