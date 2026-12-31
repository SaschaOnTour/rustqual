use crate::adapters::analyzers::iosp::classify::*;
use crate::adapters::analyzers::iosp::types::{
    CallOccurrence, Classification, ComplexityMetrics, LogicOccurrence,
};
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;
use syn::ItemImpl;

/// Parse `code`, locate the free fn named `fn_name`, and classify it against a
/// default config + a scope built from the same file. Collapses the
/// find-the-fn + classify arrange shared by the control-flow classification
/// tests.
fn classify_named_fn(code: &str, fn_name: &str) -> Classification {
    let syntax = syn::parse_file(code).unwrap();
    let scope = ProjectScope::from_files(&[("test.rs", &syntax)]);
    let config = Config::default();
    let f_fn = syntax
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Fn(f) if f.sig.ident == fn_name => Some(f),
            _ => None,
        })
        .unwrap_or_else(|| panic!("fn `{fn_name}` not found"));
    let (class, _, _) = classify_function(
        &f_fn.block,
        &config,
        &scope,
        Declared {
            name: fn_name,
            parent_type: None,
            sig: &f_fn.sig,
            outer: &[],
        },
    );
    class
}

#[test]
fn test_classify_from_findings_integration() {
    let logic = vec![];
    let own_calls = vec![CallOccurrence {
        name: "helper".to_string(),
        line: 1,
        local: None,
    }];
    assert_eq!(
        classify_from_findings(logic, own_calls),
        Classification::Integration
    );
}

#[test]
fn test_classify_from_findings_operation() {
    let logic = vec![LogicOccurrence {
        kind: "if".to_string(),
        line: 1,
    }];
    let own_calls = vec![];
    assert_eq!(
        classify_from_findings(logic, own_calls),
        Classification::Operation
    );
}

#[test]
fn test_classify_from_findings_violation() {
    let logic = vec![LogicOccurrence {
        kind: "if".to_string(),
        line: 1,
    }];
    let own_calls = vec![CallOccurrence {
        name: "helper".to_string(),
        line: 2,
        local: None,
    }];
    let result = classify_from_findings(logic, own_calls);
    assert!(
        matches!(result, Classification::Violation { .. }),
        "Expected Violation, got {:?}",
        result
    );
}

#[test]
fn test_classify_from_findings_trivial() {
    let result = classify_from_findings(vec![], vec![]);
    assert_eq!(result, Classification::Trivial);
}

#[test]
fn test_dedup_calls_no_duplicates() {
    let calls = vec![
        CallOccurrence {
            name: "a".to_string(),
            line: 1,
            local: None,
        },
        CallOccurrence {
            name: "b".to_string(),
            line: 2,
            local: None,
        },
        CallOccurrence {
            name: "c".to_string(),
            line: 3,
            local: None,
        },
    ];
    let result = dedup_calls(calls);
    assert_eq!(result.len(), 3);
}

#[test]
fn test_dedup_calls_with_duplicates() {
    let calls = vec![
        CallOccurrence {
            name: "a".to_string(),
            line: 1,
            local: None,
        },
        CallOccurrence {
            name: "b".to_string(),
            line: 2,
            local: None,
        },
        CallOccurrence {
            name: "a".to_string(),
            line: 5,
            local: None,
        },
    ];
    let result = dedup_calls(calls);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].name, "a");
    assert_eq!(result[0].line, 1);
    assert_eq!(result[1].name, "b");
}

#[test]
fn test_dedup_calls_empty() {
    let result = dedup_calls(vec![]);
    assert!(result.is_empty());
}

#[test]
fn test_build_classification_result_operation() {
    let logic = vec![LogicOccurrence {
        kind: "if".to_string(),
        line: 1,
    }];
    let metrics = ComplexityMetrics {
        logic_count: 1,
        call_count: 0,
        max_nesting: 1,
        cognitive_complexity: 1,
        cyclomatic_complexity: 2,
        ..Default::default()
    };
    let (class, result_metrics, own_calls) = build_classification_result(logic, vec![], metrics);
    assert_eq!(class, Classification::Operation);
    assert!(own_calls.0.is_empty() && own_calls.1.is_empty());
    let m = result_metrics.unwrap();
    assert_eq!(m.logic_count, 1);
    assert_eq!(m.call_count, 0);
    assert_eq!(m.max_nesting, 1);
    assert_eq!(m.cognitive_complexity, 1);
    assert_eq!(m.cyclomatic_complexity, 2);
}

#[test]
fn test_build_classification_result_trivial() {
    let metrics = ComplexityMetrics {
        cyclomatic_complexity: 1,
        ..Default::default()
    };
    let (class, result_metrics, _own_calls) = build_classification_result(vec![], vec![], metrics);
    assert_eq!(class, Classification::Trivial);
    assert_eq!(result_metrics.unwrap().cyclomatic_complexity, 1);
}

#[test]
fn test_build_classification_result_returns_call_names() {
    let calls = vec![
        CallOccurrence {
            name: "alpha".to_string(),
            line: 1,
            local: None,
        },
        CallOccurrence {
            name: "beta".to_string(),
            line: 2,
            local: None,
        },
        CallOccurrence {
            name: "alpha".to_string(),
            line: 3,
            local: None,
        },
    ];
    let metrics = ComplexityMetrics {
        call_count: 3,
        cyclomatic_complexity: 1,
        ..Default::default()
    };
    let (_class, _metrics, own_calls) = build_classification_result(vec![], calls, metrics);
    assert_eq!(own_calls.0, vec!["alpha", "beta"]);
}

#[test]
fn test_extract_type_name_simple() {
    let item: ItemImpl = syn::parse_quote! { impl Foo {} };
    assert_eq!(extract_type_name(&item), Some("Foo".to_string()));
}

#[test]
fn test_extract_type_name_generic() {
    let item: ItemImpl = syn::parse_quote! { impl Foo<T> {} };
    let name = extract_type_name(&item).unwrap();
    assert!(
        name.starts_with("Foo<"),
        "Expected 'Foo<...>', got '{name}'"
    );
    assert!(name.contains('T'), "Expected type param T in '{name}'");
}

#[test]
fn a_type_in_parentheses_or_a_group_is_named_by_what_it_holds() {
    let item: ItemImpl = syn::parse_quote! { impl ((Foo)) {} };
    assert_eq!(extract_type_name(&item).as_deref(), Some("Foo"));
    let mut item: ItemImpl = syn::parse_quote! { impl Foo {} };
    let inner = (*item.self_ty).clone();
    *item.self_ty = syn::Type::Group(syn::TypeGroup {
        group_token: Default::default(),
        elem: Box::new(inner),
    });
    assert_eq!(extract_type_name(&item).as_deref(), Some("Foo"));
}

#[test]
fn a_type_no_path_names_is_spelled_as_rust_qualifies_it() {
    let cases: [(ItemImpl, &str); 4] = [
        (syn::parse_quote! { impl dyn T {} }, "<dyn T>"),
        (syn::parse_quote! { impl<'a> &'a Foo {} }, "<&'a Foo>"),
        (syn::parse_quote! { impl () {} }, "<()>"),
        (
            syn::parse_quote! { impl dyn Fn() -> u8 {} },
            "<dyn Fn() -> u8>",
        ),
    ];
    for (item, expected) in cases {
        assert_eq!(extract_type_name(&item).as_deref(), Some(expected));
    }
}

#[test]
fn test_for_loop_delegation_is_integration() {
    let class = classify_named_fn(
        r#"
        fn process(_x: i32) {}
        fn f(items: Vec<i32>) {
            for x in items {
                process(x);
            }
        }
    "#,
        "f",
    );
    assert_eq!(
        class,
        Classification::Integration,
        "For-loop with delegation-only body should be Integration, got {class:?}"
    );
}

#[test]
fn test_for_loop_with_logic_is_violation() {
    let class = classify_named_fn(
        r#"
        fn process(_x: i32) {}
        fn f(items: Vec<i32>) {
            for x in items {
                if x > 0 {
                    process(x);
                }
            }
        }
    "#,
        "f",
    );
    assert!(
        matches!(class, Classification::Violation { .. }),
        "For-loop with logic should be Violation, got {class:?}"
    );
}
