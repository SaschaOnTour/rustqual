//! `validate_thresholds`: values that would otherwise be accepted and quietly
//! disable a check, or break it.

use crate::config::{validate_thresholds, Config};

fn validated(toml: &str) -> Result<(), String> {
    let config: Config = toml::from_str(toml).expect("valid TOML");
    validate_thresholds(&config)
}

#[track_caller]
fn assert_rejected(section: &str, key: &str, value: &str) {
    let error = validated(&format!("[{section}]\n{key} = {value}\n"))
        .expect_err(&format!("[{section}] {key} = {value} must be rejected"));
    assert!(error.contains(&format!("[{section}].{key}")), "{error}");
}

#[test]
fn a_similarity_threshold_outside_zero_to_one_is_rejected() {
    for value in ["85.0", "1.1", "-1.0", "nan", "inf"] {
        assert_rejected("duplicates", "similarity_threshold", value);
    }
}

#[test]
fn the_bounds_of_the_similarity_interval_are_valid() {
    for value in ["0.0", "0.85", "1.0"] {
        let toml = format!("[duplicates]\nsimilarity_threshold = {value}\n");
        assert_eq!(validated(&toml), Ok(()), "{value}");
    }
}

/// An instability is a share between 0 and 1: `nan` or `inf` reported nothing
/// at all, a negative limit every module something depends on.
#[test]
fn an_instability_limit_outside_zero_to_one_is_rejected() {
    for value in ["1.1", "-0.1", "nan", "inf"] {
        assert_rejected("coupling", "max_instability", value);
    }
    for value in ["0.0", "0.8", "1.0"] {
        let toml = format!("[coupling]\nmax_instability = {value}\n");
        assert_eq!(validated(&toml), Ok(()), "{value}");
    }
}

#[test]
fn an_empty_fragment_window_is_rejected() {
    assert_rejected("duplicates", "min_statements", "0");
}

#[test]
fn a_zero_file_length_is_rejected_for_production_and_tests() {
    assert_rejected("srp", "file_length", "0");
    assert_rejected("tests", "file_length", "0");
}

#[test]
fn the_default_config_is_valid() {
    assert_eq!(validate_thresholds(&Config::default()), Ok(()));
}

/// `nearly_full` is the share of `file_length` from which a file gets a note:
/// 0 would call every file nearly full, above 1 none.
#[test]
fn a_nearly_full_share_outside_zero_to_one_is_rejected() {
    for value in ["0.0", "-0.1", "1.1", "nan", "inf"] {
        assert_rejected("srp", "nearly_full", value);
    }
    for value in ["0.5", "0.9", "1.0"] {
        let toml = format!("[srp]\nnearly_full = {value}\n");
        assert_eq!(validated(&toml), Ok(()), "{value}");
    }
}

/// The two word lists of SRP-004 come from the config file.
#[test]
fn the_topicless_name_lists_are_read_from_the_config() {
    let toml = "[srp]\ntopicless_names = [\"glue\"]\nsplit_names = []\n";
    let config: crate::config::Config = toml::from_str(toml).expect("valid config");
    assert_eq!(config.srp.topicless_names, ["glue"]);
    assert!(config.srp.split_names.is_empty());
}
