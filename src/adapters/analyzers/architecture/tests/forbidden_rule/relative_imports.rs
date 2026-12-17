use super::*;

// ── relative imports (super / self) ───────────────────────────────────

#[test]
fn super_import_resolves_to_crate_absolute() {
    // `super::srp` from src/adapters/analyzers/iosp/mod.rs resolves to
    // src/adapters/analyzers/srp/… and must still be flagged by the
    // peer-isolation rule. Previously `super` was silently skipped.
    assert_eq!(
        hits_for(
            &[(
                "src/adapters/analyzers/iosp/mod.rs",
                "use super::srp::measure;",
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

#[test]
fn super_super_import_resolves_to_crate_absolute() {
    // Two `super`s from a nested leaf file walk up two ancestors.
    assert_eq!(
        hits_for(
            &[(
                "src/adapters/analyzers/iosp/scope.rs",
                "use super::super::srp::measure;",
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

#[test]
fn self_import_resolves_to_crate_absolute() {
    // `self::srp` from src/adapters/analyzers/mod.rs resolves to
    // src/adapters/analyzers/srp/… .
    assert_eq!(
        hits_for(
            &[("src/adapters/analyzers/mod.rs", "use self::srp::measure;")],
            rule(
                "src/adapters/analyzers/**",
                "src/adapters/analyzers/srp/**",
                "peer",
            )
        )
        .len(),
        1
    );
}

#[test]
fn super_does_not_match_unrelated_rule() {
    // Control: a super import to a non-forbidden path is not flagged.
    assert!(hits_for(
        &[(
            "src/adapters/analyzers/iosp/mod.rs",
            "use super::shared::use_tree;",
        )],
        rule(
            "src/adapters/analyzers/iosp/**",
            "src/adapters/analyzers/srp/**",
            "peers",
        )
    )
    .is_empty());
}
