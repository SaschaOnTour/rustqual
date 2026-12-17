use super::*;

// ── basic cases ────────────────────────────────────────────────────────

#[test]
fn clean_file_no_violations() {
    assert!(hits_for(
        &[("src/domain/foo.rs", "pub struct Foo;")],
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/*/**",
            "peers isolated",
        )
    )
    .is_empty());
}

#[test]
fn file_not_matching_from_is_skipped() {
    // Same import, but file is outside `from`.
    assert!(hits_for(
        &[(
            "src/domain/foo.rs",
            "use crate::adapters::analyzers::srp::X;",
        )],
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/srp/**",
            "peers isolated",
        )
    )
    .is_empty());
}

#[test]
fn from_matching_file_with_to_matching_import_flagged() {
    let hits = hits_for(
        &[(
            "src/adapters/analyzers/iosp/mod.rs",
            "use crate::adapters::analyzers::srp::Something;",
        )],
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/srp/**",
            "peers isolated",
        ),
    );
    super::assert_single_forbidden_edge(&hits, "peers isolated", "crate::adapters::analyzers::srp");
    assert_eq!(hits[0].file, "src/adapters/analyzers/iosp/mod.rs");
}

#[test]
fn import_of_different_module_same_adapter_tree_ok_when_to_is_peer_only() {
    // iosp importing from its own tree is fine.
    // `to` only matches analyzers/<something> but must NOT include iosp itself.
    // Use an except to exclude iosp.
    assert!(hits_for(
        &[(
            "src/adapters/analyzers/iosp/mod.rs",
            "use crate::adapters::shared::project_scope::ProjectScope;",
        )],
        rule_with_except(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/**",
            &["src/adapters/analyzers/iosp/**"],
            "isolate from peers",
        )
    )
    .is_empty());
}

// ── except handling ────────────────────────────────────────────────────

#[test]
fn except_suppresses_specific_targets() {
    // domain must not import from anywhere EXCEPT src/shared/**.
    let hits = hits_for(
        &[
            ("src/domain/a.rs", "use crate::shared::util::X;"),
            ("src/domain/b.rs", "use crate::adapters::mod_::Y;"),
        ],
        rule_with_except(
            "src/domain/**",
            "src/**",
            &["src/domain/**", "src/shared/**"],
            "domain isolated",
        ),
    );
    assert_eq!(hits.len(), 1, "only adapters import flagged: {hits:?}");
    assert_eq!(hits[0].file, "src/domain/b.rs");
}

#[test]
fn except_matching_any_candidate_suppresses_hit() {
    // If ANY candidate path of the import matches except, suppress.
    assert!(hits_for(
        &[(
            "src/adapters/analyzers/iosp/mod.rs",
            "use crate::adapters::analyzers::iosp::types::Foo;",
        )],
        rule_with_except(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/**",
            &["src/adapters/analyzers/iosp/**"],
            "isolate peers",
        )
    )
    .is_empty());
}

// ── resolution candidates ──────────────────────────────────────────────

#[test]
fn import_matches_leaf_module_file_candidate() {
    // `crate::a::b::c` — candidate `src/a/b/c.rs` should match `to = src/a/b/**`.
    let hits = hits_for(
        &[(
            "src/domain/x.rs",
            "use crate::adapters::analyzers::report::print;",
        )],
        rule(
            "src/domain/**",
            "src/adapters/analyzers/report/**",
            "domain → report forbidden",
        ),
    );
    assert_eq!(hits.len(), 1, "{hits:?}");
}

#[test]
fn import_matches_module_dir_mod_rs_candidate() {
    // `crate::a::b` — candidate `src/a/b/mod.rs` should match `to = src/a/b/**`.
    assert_eq!(
        hits_for(
            &[("src/domain/x.rs", "use crate::adapters::report;")],
            rule(
                "src/domain/**",
                "src/adapters/report/**",
                "domain → report forbidden",
            )
        )
        .len(),
        1
    );
}

// ── external crates ────────────────────────────────────────────────────

#[test]
fn external_crate_imports_not_affected() {
    // `tokio::spawn` has no crate-internal path; Forbidden rule is path-based
    // and should ignore it (path prefix matchers exist separately).
    assert!(hits_for(
        &[(
            "src/adapters/analyzers/iosp/mod.rs",
            "use tokio::spawn; use serde::Deserialize;",
        )],
        rule("src/adapters/analyzers/iosp/**", "**", "nothing imported",)
    )
    .is_empty());
}

#[test]
fn std_import_is_ignored() {
    // `std::…` has no in-crate file path and is left for other
    // architecture rules (symbol patterns) to handle.
    // `self::…` and `super::…` are NOT ignored — they are normalised
    // to their crate-absolute form (covered by the dedicated
    // self_/super_ tests above).
    assert!(hits_for(
        &[("src/adapters/analyzers/iosp/mod.rs", "use std::io;")],
        rule("src/adapters/analyzers/iosp/**", "**", "std not matched",)
    )
    .is_empty());
}

// ── multiple rules ─────────────────────────────────────────────────────

#[test]
fn multiple_rules_evaluated_independently() {
    let fx = Fixture::new(&[(
        "src/adapters/analyzers/iosp/mod.rs",
        "use crate::adapters::analyzers::srp::X; use crate::adapters::report::Y;",
    )]);
    let rules = vec![
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/srp/**",
            "peers",
        ),
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/report/**",
            "no reports",
        ),
    ];
    let hits = run(&fx, &rules);
    assert_eq!(hits.len(), 2, "one hit per rule: {hits:?}");
    let reasons: Vec<&str> = hits
        .iter()
        .filter_map(|h| match &h.kind {
            ViolationKind::ForbiddenEdge { reason, .. } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    assert!(reasons.contains(&"peers"));
    assert!(reasons.contains(&"no reports"));
}

// ── grouped imports ────────────────────────────────────────────────────

#[test]
fn grouped_use_flags_each_matching_leaf() {
    assert_eq!(
        hits_for(
            &[(
                "src/adapters/analyzers/iosp/mod.rs",
                "use crate::{adapters::analyzers::srp::X, domain::Y};",
            )],
            rule(
                "src/adapters/analyzers/iosp/**",
                "src/adapters/analyzers/srp/**",
                "peers",
            )
        )
        .len(),
        1
    );
}
