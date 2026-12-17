mod basics;
mod certainty;
mod namesakes;
mod test_seams;

use crate::adapters::analyzers::structural::sit::*;
use crate::adapters::analyzers::structural::{StructuralWarning, StructuralWarningKind};
use crate::config::StructuralConfig;

fn detect_from(source: &str) -> Vec<StructuralWarning> {
    super::detect_meta(&super::parse_single(source), detect_sit)
}

fn detect_files(sources: &[(&str, &str)]) -> Vec<StructuralWarning> {
    super::detect_meta(&super::parse_multi(sources), detect_sit)
}

/// Every workspace in `cases` produces no SIT finding.
fn assert_no_sit(cases: &[&[(&str, &str)]]) {
    for files in cases {
        let w = detect_files(files);
        assert!(w.is_empty(), "{files:?}: {w:?}");
    }
}
