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
    read_coverage_report(&mut config, cli)?;
    read_cargo(&mut config, cli)?;
    read_index(&mut config, cli)?;
    config.root = cli.path.clone();
    Ok(config)
}

/// `config` with the crate targets, the index and the coverage report as
/// they are now. Watch mode runs for as long as the code changes; the index
/// is judged by its age, the targets are asked again (a `Cargo.toml` may
/// have changed; where they are required and cargo cannot answer, the run
/// is skipped with the error), and the coverage report is read again, from
/// a file only, and checked as at the start: one that is no JSON export
/// skips the run with the error (`None`) instead of a run without its
/// measurement.
/// Operation: clone and read, errors are only reported.
pub(crate) fn with_current_inputs(config: &Config, path: &Path) -> Option<Config> {
    let mut config = config.clone();
    let warning = config.read_cargo(path);
    let warning = warning.map_err(|error| eprintln!("Error: {error}")).ok()?;
    warning
        .iter()
        .for_each(|warning| eprintln!("Warning: {warning}"));
    let read = |config: &mut Config| config.read_index(path);
    if let Err(error) = read(&mut config) {
        eprintln!("Warning: {error}");
    }
    config.read_coverage_in_watch();
    let checked = check_coverage(&config);
    checked.map_err(|error| eprintln!("Error: {error}")).ok()?;
    Some(config)
}

/// `--stamp-index`: stamp the configured indexes; the stamps written, exit 2
/// with the reason if one is refused.
/// Operation: delegation, the error reported.
pub(crate) fn stamp_index(config: &Config, path: &Path) -> Result<Vec<String>, i32> {
    config.stamp_index(path).map_err(report_config_error)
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

/// Read the SCIP indexes for the analysis; `--stamp-index` reads each
/// itself, as it judges it.
/// Operation: mode test, the read delegated.
fn read_index(config: &mut Config, cli: &Cli) -> Result<(), i32> {
    if cli.stamp_index {
        return Ok(());
    }
    config.read_index(&cli.path).map_err(report_config_error)
}

/// Read the crate targets from `cargo metadata` as the config asks: a
/// warning where it does without them, exit 2 where they are required;
/// `--explain` and `--stamp-index` need none.
/// Operation: mode test, the read delegated.
fn read_cargo(config: &mut Config, cli: &Cli) -> Result<(), i32> {
    if cli.explain.is_some() || cli.stamp_index {
        return Ok(());
    }
    let warning = config.read_cargo(&cli.path).map_err(report_config_error)?;
    warning
        .iter()
        .for_each(|warning| eprintln!("Warning: {warning}"));
    Ok(())
}

/// Read the coverage report asked for, once (in watch mode from a file
/// only, as every run reads it again): a report that is no JSON export
/// (LCOV, which is no longer read) stops the run, as an index does;
/// `--explain` and `--stamp-index` read no report and are not stopped by
/// one (a pipe would keep the stamp waiting for its writer).
/// Operation: mode tests, the read and the check delegated.
fn read_coverage_report(config: &mut Config, cli: &Cli) -> Result<(), i32> {
    if cli.explain.is_some() || cli.stamp_index {
        return Ok(());
    }
    match cli.watch {
        true => config.read_coverage_in_watch(),
        false => config.read_coverage(),
    }
    check_coverage(config).map_err(report_config_error)
}

/// Whether the coverage report read, where it could be read, can be a JSON
/// export: UTF-8 text that starts an object. One that cannot be read
/// passes: the analysis warns and does without it (a `coverage_file` a CI
/// job writes, missing locally).
/// Operation: option handling, the check delegated.
pub(crate) fn check_coverage(config: &Config) -> Result<(), String> {
    use crate::adapters::analyzers::tq::llvm_json::{check_text, AN_EXPORT};
    let read = config.coverage.iter();
    let mut texts = read.filter_map(|file| Some((file, file.text.as_ref().ok()?)));
    texts.try_for_each(|(file, text)| match file.no_utf8 {
        true => Err(format!(
            "the coverage report {} is no UTF-8 text (a shell may have written it as UTF-16: write it with `--output-path`); {AN_EXPORT}",
            file.path
        )),
        false => check_text(&file.path, text),
    })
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
    if let Some(mode) = cli.cargo_metadata.as_deref() {
        config.cargo_metadata = match mode {
            "required" => config::CargoMetadata::Required,
            "off" => config::CargoMetadata::Off,
            _ => config::CargoMetadata::Auto,
        };
    }
    if !cli.scip.is_empty() {
        let paths = cli.scip.iter().map(|path| path.display().to_string());
        config.scip_index = paths.collect();
    }
}
