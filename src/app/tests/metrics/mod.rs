//! Tests for app::metrics — parameter-count SRP warnings, SDP/DRY/inverse
//! suppression marking. Split into focused sub-files (each ≤ the SRP
//! file-length cap); shared imports + make_func/make_srp/dry_suppression_at/
//! dry_group_fixtures helpers live here and reach the sub-modules via
//! `use super::*`.

pub(super) use crate::adapters::analyzers::dry::boilerplate::BoilerplateFind;
pub(super) use crate::adapters::analyzers::dry::fragments::{FragmentEntry, FragmentGroup};
pub(super) use crate::adapters::analyzers::dry::functions::{
    DuplicateEntry, DuplicateGroup, DuplicateKind,
};
pub(super) use crate::adapters::analyzers::dry::match_patterns::{
    RepeatedMatchEntry, RepeatedMatchGroup,
};
pub(super) use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};
pub(super) use crate::app::dry_suppressions::{mark_dry_suppressions, mark_inverse_suppressions};
pub(super) use crate::app::metrics::*;
pub(super) use crate::app::srp_suppressions::mark_srp_suppressions;
pub(super) use crate::config::sections::SrpConfig;
pub(super) use crate::findings::Suppression;
pub(super) use crate::report::Summary;

mod counters;
mod dry_detection;
mod fragment_pairs;
mod inverse_sides;
mod param_warnings;
mod srp_suppression;
mod srp_targeted;
mod suppression;

pub(super) fn make_func(name: &str, param_count: usize, trait_impl: bool) -> FunctionAnalysis {
    FunctionAnalysis {
        parameter_count: param_count,
        is_trait_impl: trait_impl,
        ..crate::report::test_support::make_result(name, Classification::Operation)
    }
}

pub(super) fn make_srp() -> crate::adapters::analyzers::srp::SrpAnalysis {
    crate::adapters::analyzers::srp::SrpAnalysis {
        struct_warnings: vec![],
        module_warnings: vec![],
        param_warnings: vec![],
        name_warnings: vec![],
        file_lengths: vec![],
    }
}

/// A single `qual:allow(dry, <target>)` suppression at `line` in `test.rs`.
pub(super) fn dry_suppression_at(
    line: usize,
    target: &str,
) -> std::collections::HashMap<String, Vec<Suppression>> {
    [(
        "test.rs".to_string(),
        vec![Suppression {
            spot: crate::domain::MarkerSpot::at(line),
            dimensions: vec![crate::findings::Dimension::Dry],
            reason: None,
            target: Some(crate::domain::SuppressionTarget::Boolean {
                name: target.into(),
            }),
        }],
    )]
    .into()
}

pub(super) type DryFixtures = (
    DuplicateGroup,
    RepeatedMatchGroup,
    FragmentGroup,
    BoilerplateFind,
);

/// One fixture per DRY group kind, each with an entry on line 5.
pub(super) fn dry_group_fixtures() -> DryFixtures {
    (
        DuplicateGroup {
            entries: vec![DuplicateEntry {
                column: 0,
                name: "as_str".to_string(),
                qualified_name: "Foo::as_str".to_string(),
                file: "test.rs".to_string(),
                line: 5,
            }],
            kind: DuplicateKind::NearDuplicate {
                similarity: 0.91,
                first_side: 1,
            },
            suppressed: false,
        },
        RepeatedMatchGroup {
            enum_name: "MyEnum".to_string(),
            entries: vec![RepeatedMatchEntry {
                function_at: (0, 0),
                file: "test.rs".to_string(),
                line: 5,
                column: 0,
                function_name: "handle_a".to_string(),
                arm_count: 5,
            }],
            suppressed: false,
        },
        FragmentGroup {
            entries: vec![FragmentEntry {
                function_at: (0, 0),
                function: 1,
                qualified_name: "foo".to_string(),
                file: "test.rs".to_string(),
                start_line: 5,
                start_column: 0,
                end_line: 10,
                first_stmt: 0,
                overlap_stmt: None,
            }],
            statement_count: 3,
            suppressed: false,
            context: None,
            used_markers: vec![],
        },
        BoilerplateFind {
            function_column: None,
            pattern_id: "BP-003".to_string(),
            file: "test.rs".to_string(),
            line: 5,
            struct_name: Some("MyStruct".to_string()),
            description: "3 trivial getters".to_string(),
            suggestion: "Consider derive macro".to_string(),
            suppressed: false,
        },
    )
}
