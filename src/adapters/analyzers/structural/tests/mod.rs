mod btc;
mod deh;
mod iet;
mod nms;
mod oi;
mod root;
mod sit;
mod slm;

/// Shared parsing helpers for structural-check unit tests. All test
/// files under this module parse fixtures into the same
/// `(path, content, syn::File)` triple the production code sees; this
/// helper pair centralises the boilerplate.
pub(super) fn parse_single(source: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(source).expect("test source");
    vec![("test.rs".to_string(), source.to_string(), syntax)]
}

pub(super) fn parse_multi(sources: &[(&str, &str)]) -> Vec<(String, String, syn::File)> {
    sources
        .iter()
        .map(|(path, src)| {
            let syntax = syn::parse_file(src).expect("test source");
            ((*path).to_string(), (*src).to_string(), syntax)
        })
        .collect()
}

use super::{StructuralMetadata, StructuralWarning};
use crate::config::StructuralConfig;
use std::collections::HashSet;

fn cfg_test_files_of(parsed: &[(String, String, syn::File)]) -> HashSet<String> {
    crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths(parsed)
}

fn warnings_from(run: impl FnOnce(&mut Vec<StructuralWarning>)) -> Vec<StructuralWarning> {
    let mut warnings = Vec::new();
    run(&mut warnings);
    warnings
}

/// Run a parsed-tree structural detector (deh/iet/slm/nms/btc shape) over a
/// single-file fixture, returning its warnings. Centralises the
/// `parse_single → config → cfg_test_files → detect → warnings` boilerplate.
pub(super) fn detect_single(
    source: &str,
    detect: impl Fn(
        &mut Vec<StructuralWarning>,
        &[(String, String, syn::File)],
        &StructuralConfig,
        &HashSet<String>,
    ),
) -> Vec<StructuralWarning> {
    detect_single_with(source, &StructuralConfig::default(), detect)
}

fn detect_single_with(
    source: &str,
    config: &StructuralConfig,
    detect: impl Fn(
        &mut Vec<StructuralWarning>,
        &[(String, String, syn::File)],
        &StructuralConfig,
        &HashSet<String>,
    ),
) -> Vec<StructuralWarning> {
    let parsed = parse_single(source);
    let cfg_test_files = cfg_test_files_of(&parsed);
    warnings_from(|w| detect(w, &parsed, config, &cfg_test_files))
}

/// Run a metadata-based structural detector (sit/oi shape) over an
/// already-parsed fixture, returning its warnings. Shared by the single-file
/// (sit) and multi-file (oi) callers via the appropriate `parse_*` helper.
pub(super) fn detect_meta(
    parsed: &[(String, String, syn::File)],
    detect: impl Fn(&mut Vec<StructuralWarning>, &StructuralMetadata, &StructuralConfig),
) -> Vec<StructuralWarning> {
    detect_meta_with(parsed, &StructuralConfig::default(), detect)
}

fn detect_meta_with(
    parsed: &[(String, String, syn::File)],
    config: &StructuralConfig,
    detect: impl Fn(&mut Vec<StructuralWarning>, &StructuralMetadata, &StructuralConfig),
) -> Vec<StructuralWarning> {
    let meta = super::collect_metadata(
        parsed,
        &cfg_test_files_of(parsed),
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(parsed, None),
    );
    warnings_from(|w| detect(w, &meta, config))
}

/// Assert that a parsed-tree detector reports `source` under the default
/// config and reports nothing under `disabled`. The first half keeps the
/// second from passing on a fixture that would never fire.
#[track_caller]
pub(super) fn assert_single_check_disabled(
    source: &str,
    disabled: StructuralConfig,
    detect: impl Fn(
        &mut Vec<StructuralWarning>,
        &[(String, String, syn::File)],
        &StructuralConfig,
        &HashSet<String>,
    ),
) {
    assert!(!detect_single(source, &detect).is_empty());
    assert!(detect_single_with(source, &disabled, &detect).is_empty());
}

/// [`assert_single_check_disabled`] for the metadata-based detectors.
#[track_caller]
pub(super) fn assert_meta_check_disabled(
    source: &str,
    disabled: StructuralConfig,
    detect: impl Fn(&mut Vec<StructuralWarning>, &StructuralMetadata, &StructuralConfig),
) {
    let parsed = parse_single(source);
    assert!(!detect_meta(&parsed, &detect).is_empty());
    assert!(detect_meta_with(&parsed, &disabled, &detect).is_empty());
}
