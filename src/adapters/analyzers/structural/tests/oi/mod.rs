mod locations;
mod module_tree;
mod namesakes;

use crate::adapters::analyzers::structural::collect_metadata;
use crate::adapters::analyzers::structural::oi::*;
use crate::adapters::analyzers::structural::{StructuralWarning, StructuralWarningKind};
use crate::config::StructuralConfig;

fn detect_multi(sources: &[(&str, &str)]) -> Vec<StructuralWarning> {
    super::detect_meta(&super::parse_multi(sources), detect_oi)
}

/// Every workspace in `cases` produces no OI finding.
fn assert_no_oi(cases: &[&[(&str, &str)]]) {
    for files in cases {
        let w = detect_multi(files);
        assert!(w.is_empty(), "{files:?}: {w:?}");
    }
}
