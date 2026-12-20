use crate::adapters::config::*;
use std::fs;
use tempfile::TempDir;

/// Load the config from a fresh directory whose `rustqual.toml` is `content`.
fn load_toml(content: &str) -> Result<Config, String> {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("rustqual.toml"), content).unwrap();
    Config::load(tmp.path())
}

// ── exclude_files ─────────────────────────────────────────────────

#[test]
fn test_excluded_file_compiled() {
    let mut cfg = Config {
        exclude_files: vec!["generated/**".into()],
        ..Config::default()
    };
    cfg.compile();
    assert!(cfg.is_excluded_file("generated/foo.rs"));
    assert!(!cfg.is_excluded_file("src/main.rs"));
}

// ── Config::load ──────────────────────────────────────────────────

#[test]
fn test_config_loads_rustqual_toml() {
    let mut cfg = load_toml(
        r#"
exclude_files = ["generated/**"]
strict_closures = true
strict_iterator_chains = true
"#,
    )
    .unwrap();
    assert_eq!(cfg.exclude_files, vec!["generated/**"]);
    assert!(cfg.strict_closures);
    assert!(cfg.strict_iterator_chains);
    // Globs are compiled on demand via compile()
    cfg.compile();
    assert!(cfg.compiled_exclude_files.is_some());
}

#[test]
fn test_load_missing_file() {
    let tmp = TempDir::new().unwrap();
    // No rustqual.toml in the temp directory → should fall back to defaults.
    let cfg = Config::load(tmp.path()).unwrap();
    assert!(!cfg.strict_closures);
}

#[test]
fn test_load_invalid_file_returns_error() {
    let result = load_toml("this is not valid toml {{{");
    assert!(result.is_err(), "Invalid TOML should produce an error");
}

#[test]
fn test_load_unknown_field_returns_error() {
    let result = load_toml(
        r#"
strict_closures = false
unknown_field = true
"#,
    );
    assert!(
        result.is_err(),
        "Unknown fields should produce an error with deny_unknown_fields"
    );
}

#[test]
fn retired_keys_do_not_stop_a_run() {
    let old = r#"
[complexity]
include_nesting_penalty = true
max_cognitive = 7
[report]
aggregation = "loc_weighted"
[architecture.call_parity]
adapters = ["cli"]
target = "app"
transparent_macros = ["instrument"]
"#;
    let config = load_toml(old).unwrap();
    assert_eq!(config.complexity.max_cognitive, 7);
    assert_eq!(config.architecture.call_parity.unwrap().target, "app");
    let keys = |content| parse(content).expect("a config").1;
    let named = [
        "complexity.include_nesting_penalty",
        "architecture.call_parity.transparent_macros",
        "report",
    ];
    assert_eq!(keys(old), named);
    assert!(keys("[complexity]\nmax_cognitive = 7").is_empty());
    // Any other key in there is a mistake, as elsewhere.
    assert!(load_toml(&old.replace("max_cognitive", "max_cognitiv")).is_err());
    assert!(load_toml(&old.replace("target =", "targte =")).is_err());
}

#[test]
fn test_default_values() {
    let cfg = Config::default();
    assert!(!cfg.strict_closures);
    assert!(!cfg.strict_iterator_chains);
    assert!(!cfg.allow_recursion);
    assert!(!cfg.strict_error_propagation);
}

#[test]
fn test_default_sub_configs() {
    let cfg = Config::default();
    assert!(cfg.complexity.enabled);
    assert!(cfg.duplicates.enabled);
    assert!(cfg.boilerplate.enabled);
    assert!(cfg.srp.enabled);
    assert!(cfg.coupling.enabled);
    assert!((cfg.max_suppression_ratio - DEFAULT_MAX_SUPPRESSION_RATIO).abs() < f64::EPSILON);
}

#[test]
fn test_load_with_sub_configs() {
    let cfg = load_toml(
        r#"
[complexity]
enabled = false
max_cognitive = 20

[duplicates]
enabled = true
similarity_threshold = 0.90
"#,
    )
    .unwrap();
    assert!(!cfg.complexity.enabled);
    assert_eq!(cfg.complexity.max_cognitive, 20);
    assert!(cfg.duplicates.enabled);
    assert!((cfg.duplicates.similarity_threshold - 0.90).abs() < f64::EPSILON);
}

#[test]
fn test_new_fields_default_false() {
    let cfg = load_toml(
        r#"
strict_closures = false
"#,
    )
    .unwrap();
    assert!(!cfg.allow_recursion);
    assert!(!cfg.strict_error_propagation);
}

#[test]
fn test_build_globset_empty() {
    let gs = build_globset(&[]);
    assert!(!gs.is_match("anything"));
}

#[test]
fn test_build_globset_patterns() {
    let gs = build_globset(&["test_*".into(), "main".into()]);
    assert!(gs.is_match("test_foo"));
    assert!(gs.is_match("main"));
    assert!(!gs.is_match("helper"));
}

#[test]
fn test_validate_weights_default_ok() {
    let cfg = Config::default();
    assert!(validate_weights(&cfg).is_ok());
}

#[test]
fn test_validate_weights_bad_sum() {
    let mut cfg = Config::default();
    cfg.weights.iosp = 0.50;
    let result = validate_weights(&cfg);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("must sum to 1.0"));
}

#[test]
fn test_validate_suppression_default_ok() {
    assert!(validate_suppression(&Config::default()).is_ok());
}

#[test]
fn test_validate_suppression_rejects_non_finite_and_negative() {
    // pin_headroom feeds `pin > value * (1 + headroom)`; inf/NaN disable the
    // too-loose check, a negative headroom makes it nonsensical. Reject all.
    for bad in [f64::INFINITY, f64::NAN, -0.1, -1.5] {
        let mut cfg = Config::default();
        cfg.suppression.pin_headroom = bad;
        let result = validate_suppression(&cfg);
        assert!(result.is_err(), "pin_headroom {bad} must be rejected");
        assert!(result.unwrap_err().contains("pin_headroom"));
    }
    // 0.0 (no headroom) is valid
    let mut cfg = Config::default();
    cfg.suppression.pin_headroom = 0.0;
    assert!(validate_suppression(&cfg).is_ok());
}

#[test]
fn test_validate_boilerplate_default_ok() {
    assert!(validate_boilerplate(&Config::default()).is_ok());
}

#[test]
fn test_validate_boilerplate_rejects_unknown_idiom_fail_loud() {
    // A typo like "write_st" would otherwise accept nothing and report
    // nothing — the silent-config failure mode. The error must name the
    // offender AND list the valid vocabulary so the fix is copyable.
    let mut cfg = Config::default();
    cfg.boilerplate.accepted_display_idioms = vec!["write_st".into()];
    let result = validate_boilerplate(&cfg);
    assert!(result.is_err(), "unknown idiom must be a config error");
    let msg = result.unwrap_err();
    assert!(msg.contains("write_st"), "must name the offender: {msg}");
    assert!(msg.contains("write_str"), "must list the vocabulary: {msg}");
    assert!(
        msg.contains("delegation"),
        "must list the vocabulary: {msg}"
    );
}

#[test]
fn test_validate_boilerplate_accepts_full_vocabulary() {
    let mut cfg = Config::default();
    cfg.boilerplate.accepted_display_idioms =
        ["write_str", "write_char", "write_macro", "delegation"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    assert!(validate_boilerplate(&cfg).is_ok());
}

#[test]
fn test_boilerplate_accepted_display_idioms_parse_and_default_empty() {
    let cfg: Config =
        toml::from_str("[boilerplate]\naccepted_display_idioms = [\"write_str\"]\n").unwrap();
    assert_eq!(
        cfg.boilerplate.accepted_display_idioms,
        vec!["write_str".to_string()]
    );
    assert!(
        Config::default()
            .boilerplate
            .accepted_display_idioms
            .is_empty(),
        "default must be empty (all trivial forms flagged)"
    );
}
