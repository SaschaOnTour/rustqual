use super::*;

// ── combined: clean trait passes all checks ───────────────────────────

#[test]
fn fully_compliant_trait_has_no_hits() {
    let mut rule = empty();
    rule.receiver_may_be = Some(vec!["shared_ref".into()]);
    rule.methods_must_be_async = Some(true);
    rule.forbidden_return_type_contains = vec!["anyhow::".into()];
    rule.required_supertraits_contain = vec!["Send".into(), "Sync".into()];
    rule.must_be_object_safe = Some(true);
    let src = r#"
        pub trait Svc: Send + Sync {
            async fn read(&self) -> Result<String, MyError>;
        }
    "#;
    assert!(run("any.rs", src, &rule).is_empty());
}

// ── trait inside inline module is still checked ──────────────────────

#[test]
fn trait_inside_inline_module_is_checked() {
    let mut rule = empty();
    rule.forbidden_return_type_contains = vec!["anyhow::".into()];
    let src = r#"
        mod inner {
            pub trait Svc {
                fn read(&self) -> anyhow::Result<()>;
            }
        }
    "#;
    let hits = run("any.rs", src, &rule);
    assert_eq!(
        checks(&hits),
        vec!["return_type"],
        "trait defined inside `mod inner {{ ... }}` must be checked"
    );
}

#[test]
fn trait_in_nested_inline_module_is_checked() {
    let mut rule = empty();
    rule.forbidden_return_type_contains = vec!["anyhow::".into()];
    let src = r#"
        mod outer {
            pub mod middle {
                pub mod inner {
                    pub trait Svc {
                        fn read(&self) -> anyhow::Result<()>;
                    }
                }
            }
        }
    "#;
    let hits = run("any.rs", src, &rule);
    assert_eq!(
        checks(&hits),
        vec!["return_type"],
        "traits inside deeply nested inline modules must be checked"
    );
}

#[test]
fn trait_contract_hit_to_finding_projects_rule_id_and_fields() {
    use crate::adapters::analyzers::architecture::trait_contract_rule::hit_to_finding;
    use crate::adapters::analyzers::architecture::{MatchLocation, ViolationKind};
    let hit = MatchLocation {
        file: "src/ports/x.rs".into(),
        line: 12,
        column: 1,
        kind: ViolationKind::TraitContract {
            trait_name: "Repo".into(),
            check: "receiver",
            detail: "must take &self".into(),
        },
    };
    let f = hit_to_finding(hit);
    assert_eq!(f.file, "src/ports/x.rs");
    assert_eq!(f.line, 12);
    assert_eq!(f.column, 1);
    assert_eq!(f.dimension, crate::domain::Dimension::Architecture);
    assert_eq!(
        f.rule_id, "architecture/trait_contract/receiver",
        "rule id embeds the check name (pins the TraitContract arm)"
    );
    assert_eq!(f.severity, crate::domain::Severity::High);
}

#[test]
fn render_type_collapses_path_colons() {
    use crate::adapters::analyzers::architecture::trait_contract_rule::rendering::render_type;
    let ty: syn::Type = syn::parse_str("std::fmt::Debug").unwrap();
    assert_eq!(
        render_type(&ty),
        "std::fmt::Debug",
        "`::` closed up, no stray spaces"
    );
    let generic: syn::Type = syn::parse_str("Vec<String>").unwrap();
    assert_eq!(render_type(&generic), "Vec<String>");
}
