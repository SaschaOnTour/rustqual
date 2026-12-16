use super::*;

// `collect_all_calls` must see calls in various syntactic forms and route them
// to the production vs test set by scope: calls inside `assert!` / `assert_eq!`
// within a `#[test]` count as TEST calls; a `&fn` passed as an argument and a
// bare fn name in a struct field count as PRODUCTION calls.
// (label, code, in_test_scope, callee)
const CALL_FORM_CASES: &[(&str, &str, bool, &str)] = &[
    (
        "call inside assert!() in a #[test]",
        r#"
            fn helper() -> bool { true }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn test_it() {
                    assert!(helper());
                }
            }
            "#,
        true,
        "helper",
    ),
    (
        "call inside assert_eq!() in a #[test]",
        r#"
            fn compute() -> usize { 42 }
            #[cfg(test)]
            mod tests {
                use super::*;
                #[test]
                fn test_it() {
                    assert_eq!(compute(), 42);
                }
            }
            "#,
        true,
        "compute",
    ),
    (
        "&fn passed as a closure argument",
        r#"
            fn format_item(s: &str) -> String { s.to_string() }

            fn process(items: &[&str], transform: &dyn Fn(&str) -> String) {
                items.iter().for_each(|i| { transform(i); });
            }

            fn run() {
                process(&["a"], &format_item);
            }
            "#,
        false,
        "format_item",
    ),
    (
        "bare fn name in a struct field",
        r#"
            struct Config { handler: fn() -> i32 }
            fn my_handler() -> i32 { 42 }
            fn setup() -> Config {
                Config { handler: my_handler }
            }
            "#,
        false,
        "my_handler",
    ),
];

#[test]
fn collect_all_calls_recognizes_call_forms() {
    for (label, code, in_test_scope, callee) in CALL_FORM_CASES {
        let (prod_calls, test_calls) = collected_calls(code);
        let set = if *in_test_scope {
            &test_calls
        } else {
            &prod_calls
        };
        assert!(
            set.contains(*callee),
            "case {label}: callee `{callee}` not found in {set:?}"
        );
    }
}

#[test]
fn test_collect_cfg_test_file_paths_inline_mod_ignored() {
    // Inline #[cfg(test)] mod (with body) should NOT produce entries
    let code = r#"
        #[cfg(test)]
        mod tests {
            fn helper() {}
        }
    "#;
    let ast = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), ast)];
    let result = collect_cfg_test_file_paths(&parsed);
    assert!(
        result.is_empty(),
        "Inline cfg(test) mod should not produce cfg-test file entries"
    );
}
