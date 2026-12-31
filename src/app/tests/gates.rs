//! `app::exit_gates` + `app::setup` use-case tests: the suppression-ratio
//! warning builder, the per-gate `Result` checks, the composed
//! `apply_exit_gates` stack, and config-load error mapping. Split out of
//! `run.rs` to keep both test files under the test-file length baseline.
use crate::adapters::source::tests::scip_bytes::{document, index};
use crate::app::exit_gates::{
    apply_exit_gates, check_default_fail, check_fail_on_warnings, check_min_quality_score,
    check_quality_gates, suppression_ratio_warning,
};
use crate::app::setup::with_current_inputs;
use crate::cli::Cli;
use crate::config::Config;
use clap::Parser;

#[test]
fn test_check_fail_on_warnings_passes_when_no_warnings() {
    let mut config = Config::default();
    config.fail_on_warnings = true;
    let summary = crate::report::Summary {
        total: 10,
        ..Default::default()
    };
    assert!(check_fail_on_warnings(&config, &summary).is_ok());
}

#[test]
fn test_check_fail_on_warnings_passes_when_disabled() {
    let config = Config::default(); // fail_on_warnings = false
    let summary = crate::report::Summary {
        total: 10,
        suppression_ratio_exceeded: true,
        ..Default::default()
    };
    assert!(check_fail_on_warnings(&config, &summary).is_ok());
}

#[test]
fn test_check_fail_on_warnings_exits_when_triggered() {
    let mut config = Config::default();
    config.fail_on_warnings = true;
    let summary = crate::report::Summary {
        total: 10,
        suppression_ratio_exceeded: true,
        ..Default::default()
    };
    assert_eq!(check_fail_on_warnings(&config, &summary), Err(1));
}

#[test]
fn test_min_quality_score_cli_parse() {
    let cli = Cli::parse_from(["test", "--min-quality-score", "80.0"]);
    assert!((cli.min_quality_score.unwrap() - 80.0).abs() < f64::EPSILON);
}

#[test]
fn test_check_quality_gates_passes() {
    let cli = Cli::parse_from(["test", "--min-quality-score", "50.0"]);
    let mut summary = crate::report::Summary {
        total: 10,
        iosp_score: 1.0,
        ..Default::default()
    };
    summary.compute_quality_score(&crate::config::sections::DEFAULT_QUALITY_WEIGHTS);
    assert!(check_quality_gates(&cli, &summary).is_ok());
}

#[test]
fn test_check_min_quality_score_below_threshold() {
    let mut summary = crate::report::Summary {
        total: 10,
        ..Default::default()
    };
    summary.quality_score = 0.5;
    assert_eq!(check_min_quality_score(90.0, &summary), Err(1));
}

#[test]
fn test_check_min_quality_score_above_threshold() {
    let mut summary = crate::report::Summary {
        total: 10,
        ..Default::default()
    };
    summary.quality_score = 0.95;
    assert!(check_min_quality_score(90.0, &summary).is_ok());
}

#[test]
fn test_check_quality_gates_below_threshold() {
    let cli = Cli::parse_from(["test", "--min-quality-score", "90.0"]);
    let summary = crate::report::Summary {
        total: 10,
        quality_score: 0.5,
        ..Default::default()
    };
    assert_eq!(check_quality_gates(&cli, &summary), Err(1));
}

#[test]
fn test_check_quality_gates_no_gate_set() {
    let cli = Cli::parse_from(["test"]);
    let summary = crate::report::Summary {
        total: 10,
        ..Default::default()
    };
    assert!(check_quality_gates(&cli, &summary).is_ok());
}

#[test]
fn test_check_min_quality_score_exactly_at_threshold_passes() {
    // The gate fails only *below* the floor; exactly at it passes. Pins the
    // `actual < min_score` comparison against `<=` (which would reject 80==80).
    let mut summary = crate::report::Summary {
        total: 10,
        ..Default::default()
    };
    summary.quality_score = 0.8; // 80.0% after the percentage multiplier
    assert!(
        check_min_quality_score(80.0, &summary).is_ok(),
        "score exactly at the floor must pass"
    );
}

#[test]
fn test_apply_exit_gates_returns_err_on_findings() {
    // End-to-end: a clean config + a summary carrying findings must make the
    // composed gate stack return Err(1) (via check_default_fail). Pins
    // `apply_exit_gates` against being replaced by `Ok(())`.
    let cli = Cli::parse_from(["test"]);
    let config = Config::default();
    let summary = crate::report::Summary {
        total: 10,
        violations: 3,
        ..Default::default()
    };
    assert_eq!(apply_exit_gates(&cli, &config, &summary), Err(1));
}

#[test]
fn test_suppression_ratio_warning_message_gating() {
    // The pure message builder returns Some only when the ratio is exceeded and
    // at least one function was analysed. The three rows pin every clause of the
    // `!exceeded || total == 0` guard: delete-`!`, `||`→`&&`, and `==`→`!=`.
    // (exceeded, total, expect_message)
    let cases = [(true, 10, true), (false, 10, false), (true, 0, false)];
    for (exceeded, total, expect) in cases {
        let summary = crate::report::Summary {
            total,
            all_suppressions: 4,
            suppression_ratio_exceeded: exceeded,
            ..Default::default()
        };
        assert_eq!(
            suppression_ratio_warning(&summary, 0.1).is_some(),
            expect,
            "exceeded={exceeded} total={total}"
        );
    }
}

#[test]
fn test_setup_config_missing_explicit_file_returns_exit_code_2() {
    // An explicit `--config` path that doesn't exist flows through
    // `load_explicit_config` → `report_config_error`, which prints to stderr
    // and maps to exit code 2. Pins `report_config_error`'s `2` (vs 0/-1/1) and
    // `load_explicit_config` against returning `Ok(Default::default())`.
    let cli = Cli::parse_from(["test", "--config", "/no/such/rustqual.toml"]);
    assert_eq!(crate::app::setup::setup_config(&cli).err(), Some(2));
}

#[test]
fn a_scip_index_that_cannot_be_read_stops_the_run() {
    let no_index = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    for path in ["/no/such/index.scip", no_index] {
        let cli = Cli::parse_from(["test", "--scip", path]);
        assert_eq!(
            crate::app::setup::setup_config(&cli).err(),
            Some(2),
            "{path}"
        );
    }
}

/// A coverage report that is LCOV, which is no longer read, stops the run
/// and says what to write instead; a JSON export passes, and so does a
/// report that is missing (the analysis warns and does without, as a
/// `coverage_file` a CI job writes is missing locally). `--explain` reads no
/// report and is never stopped by one.
#[test]
fn a_coverage_report_that_is_no_export_stops_the_run() {
    let dir = tempfile::Builder::new().prefix("cov_").tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
    let setup = |args: &[&str]| crate::app::setup::setup_config(&Cli::parse_from(args)).err();
    std::fs::write(
        path("lcov.info"),
        "TN:\nSF:src/lib.rs\nFNDA:1,q\nend_of_record\n",
    )
    .unwrap();
    std::fs::write(path("coverage.json"), "\n {\"data\":[]}").unwrap();
    assert_eq!(setup(&["test", "--coverage", &path("lcov.info")]), Some(2));
    assert_eq!(setup(&["test", "--coverage", &path("coverage.json")]), None);
    assert_eq!(setup(&["test", "--coverage", &path("none.json")]), None);
    // An empty file is no export either, nor is one of blanks alone.
    std::fs::write(path("empty.json"), " \n").unwrap();
    assert_eq!(setup(&["test", "--coverage", &path("empty.json")]), Some(2));
    let explain = [
        "test",
        "--coverage",
        &path("lcov.info"),
        "--explain",
        "TQ-004",
    ];
    assert_eq!(setup(&explain), None);
}

#[test]
fn an_index_that_is_not_used_is_a_warning() {
    let mut config = Config::default();
    let summary = crate::report::Summary {
        index_not_used: true,
        ..Default::default()
    };
    assert!(check_fail_on_warnings(&config, &summary).is_ok());
    config.fail_on_warnings = true;
    assert_eq!(check_fail_on_warnings(&config, &summary), Err(1));
}

#[test]
fn an_index_in_the_config_stands_beside_it() {
    let dir = tempfile::Builder::new().prefix("scip_").tempdir().unwrap();
    let file = dir.path().join("rustqual.toml");
    std::fs::write(&file, "scip_index = [\"a.scip\", \"/b.scip\"]").unwrap();
    let config = Config::load(dir.path()).expect("a config");
    let beside = dir.path().join("a.scip").display().to_string();
    assert_eq!(config.scip_index, [beside, "/b.scip".to_string()]);
}

#[test]
fn a_file_that_is_excluded_does_not_make_the_index_old() {
    let dir = tempfile::Builder::new().prefix("scip_").tempdir().unwrap();
    let path = dir.path().join("index.scip");
    std::fs::write(&path, index("", &[document("a.rs", &[])])).unwrap();
    std::fs::write(dir.path().join("a.rs"), "").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::create_dir(dir.path().join("build")).unwrap();
    let out = std::fs::File::create(dir.path().join("build/out.rs")).unwrap();
    out.set_modified(later).unwrap();
    let outdated = |excluded: &str| {
        let mut config = Config::default();
        config.exclude_files = vec![excluded.to_string()];
        config.scip_index = vec![path.display().to_string()];
        config.compile();
        config.read_index(dir.path()).expect("an index");
        config.index.map(|index| index.outdated.clone())
    };
    let newer = |files: &[&str]| Some(files.iter().map(|f| f.to_string()).collect());
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(later - std::time::Duration::from_secs(1))
        .unwrap();
    assert_eq!(outdated("other/**"), newer(&["build/out.rs"]));
    assert_eq!(outdated("build/**"), newer(&[]));
}

#[test]
fn a_changed_index_is_read_again() {
    let dir = tempfile::Builder::new().prefix("scip_").tempdir().unwrap();
    let path = dir.path().join("index.scip");
    let write = |file: &str| std::fs::write(&path, index("", &[document(file, &[])])).unwrap();
    let knows = |config: &Config, file: &str| {
        let index = config.index.as_ref();
        index.map(|index| index.places(file).is_some())
    };
    write("a.rs");
    let mut config = Config::default();
    config.scip_index = vec![path.display().to_string()];
    config.read_index(dir.path()).expect("an index");
    assert_eq!(knows(&config, "b.rs"), Some(false));
    write("b.rs");
    let config = with_current_inputs(&config, dir.path()).unwrap();
    assert_eq!(knows(&config, "b.rs"), Some(true));
    std::fs::remove_file(&path).unwrap();
    let config = with_current_inputs(&config, dir.path()).unwrap();
    assert_eq!(knows(&config, "b.rs"), None);
}

#[test]
fn test_check_default_fail_with_findings() {
    assert_eq!(check_default_fail(false, 5), Err(1));
}

#[test]
fn test_check_default_fail_no_fail_mode() {
    assert!(check_default_fail(true, 5).is_ok());
}

#[test]
fn test_check_default_fail_no_findings() {
    assert!(check_default_fail(false, 0).is_ok());
}

/// A score that reaches the floor up to the last bit of a float passes; one a
/// thousandth of a percent below does not.
#[test]
fn a_score_at_the_floor_up_to_rounding_passes() {
    let at = |score: f64, floor: f64| {
        let summary = crate::report::Summary {
            quality_score: score,
            ..Default::default()
        };
        check_min_quality_score(floor, &summary).is_ok()
    };
    assert!(at(0.9999999999999992, 100.0));
    assert!(at(0.811 - 1e-16, 81.1));
    assert!(!at(0.99999, 100.0));
}
