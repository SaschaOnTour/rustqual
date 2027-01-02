//! Dead code in test code: a test entry point is a root, any other function
//! in test code that nothing calls is dead, and test code calling test code is
//! a use, so nothing there is "only used by tests".

use super::*;

pub(super) fn dead_in(files: &[(&str, &str)]) -> Vec<DeadCodeWarning> {
    let parse = |(path, code): &(&str, &str)| {
        let file = syn::parse_file(code).expect("parse failed");
        (path.to_string(), code.to_string(), file)
    };
    dead_code_warnings(&files.iter().map(parse).collect::<Vec<_>>())
}

#[test]
fn an_uncalled_helper_in_a_test_module_is_dead() {
    let code = r#"
        pub fn run() {}
        #[cfg(test)]
        mod tests {
            fn unused_helper() {}
            #[test]
            fn t() { super::run(); }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        ["unused_helper"]
    );
}

#[test]
fn a_helper_a_test_calls_is_alive_and_never_test_only() {
    let code = r#"
        #[cfg(test)]
        mod tests {
            fn helper() -> u8 { 1 }
            #[test]
            fn t() { assert_eq!(helper(), 1); }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn test_entry_points_are_roots() {
    let found = dead_in(&[
        ("src/lib.rs", ""),
        (
            "tests/a.rs",
            "#[test] fn a() {} #[tokio::test] async fn b() {} #[rstest] fn c() {}",
        ),
        ("tests/harness.rs", "fn main() { helper(); } fn helper() {}"),
    ]);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_fixture_a_test_takes_is_alive() {
    let code = r#"
        #[cfg(test)]
        mod tests {
            #[fixture]
            fn db() -> u8 { 1 }
            #[rstest]
            fn t(db: u8) { assert_eq!(db, 1); }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_shared_test_module_reports_only_what_no_test_calls() {
    let found = dead_in(&[
        ("src/lib.rs", ""),
        (
            "tests/common/mod.rs",
            "pub fn setup() {} pub fn unused_setup() {}",
        ),
        (
            "tests/a.rs",
            "mod common; #[test] fn a() { common::setup(); }",
        ),
    ]);
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        ["unused_setup"]
    );
}

#[test]
fn allow_dead_code_in_test_code_still_exempts() {
    let found = dead_in(&[
        ("src/lib.rs", ""),
        (
            "tests/common/mod.rs",
            "#![allow(dead_code)] pub fn unused_setup() {}",
        ),
        ("tests/a.rs", "mod common; #[test] fn a() {}"),
    ]);
    assert!(found.is_empty(), "{found:?}");
}

/// Rings are searched in test code too: two test helpers calling each other
/// keep nothing alive, as rustc reports them in a test build.
#[test]
fn test_helpers_that_only_call_each_other_are_dead() {
    let code = r#"
        #[cfg(test)]
        mod tests {
            fn ping(n: u8) { if n > 0 { pong(n - 1) } }
            fn pong(n: u8) { if n > 0 { ping(n - 1) } }
            #[test]
            fn t() {}
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    let mut names = names_of_kind(&found, DeadCodeKind::Uncalled);
    names.sort();
    assert_eq!(names, ["ping", "pong"]);
}

#[test]
fn a_function_in_a_test_body_that_only_calls_itself_is_missed_known_limit() {
    // Without an index, a function a body declares is reached through a
    // call only, and its own call is one: it stays unreported (rustc warns
    // about it). The index, which finds no use outside it, reports it.
    let code = r#"
        #[cfg(test)]
        mod tests {
            #[test]
            fn t() {
                fn inner(n: u8) { if n > 0 { inner(n - 1) } }
                fn first(n: u8) { if n > 0 { second(n - 1) } }
                fn second(n: u8) { first(n) }
            }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    assert!(names_of_kind(&found, DeadCodeKind::Uncalled).is_empty());
}

#[test]
fn an_uncalled_function_inside_a_test_function_is_dead() {
    let code = "#[test] fn t() { fn unused() {} assert!(true); }";
    let found = dead_code_warnings(&parse(code));
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["unused"]);
}

#[test]
fn an_uncalled_helper_in_a_cfg_test_child_file_is_dead() {
    // Whichever way the child file is found: flat, `mod.rs`, a non-mod parent.
    let cases = [
        ("src/lib.rs", "src/helpers.rs", "helpers"),
        ("src/foo/mod.rs", "src/foo/helpers/mod.rs", "helpers"),
        ("src/foo.rs", "src/foo/test_utils.rs", "test_utils"),
    ];
    for (parent, child, module) in cases {
        let parent_code = format!("pub fn prod() {{}}\n#[cfg(test)]\nmod {module};");
        let found = dead_in(&[(parent, &parent_code), (child, "pub fn test_helper() {}")]);
        let uncalled = names_of_kind(&found, DeadCodeKind::Uncalled);
        assert!(uncalled.contains(&"test_helper"), "{child}: {found:?}");
        let test_only = names_of_kind(&found, DeadCodeKind::TestOnly);
        assert!(!test_only.contains(&"test_helper"), "{child}: {found:?}");
    }
}

#[test]
fn code_of_the_tests_folder_no_test_target_mounts_is_not_judged() {
    // Cargo builds `tests/<name>.rs`, `tests/<name>/main.rs` and the modules
    // they declare; a trybuild or compiletest input beside them is no code of
    // the package, and what it leaves unused is often the point of the test.
    let found = dead_in(&[
        ("src/lib.rs", "pub fn prod() {}"),
        ("tests/it.rs", "mod common;\nfn dead_in_target() {}\n#[test] fn t() { prod_test(); prod(); }\nfn prod_test() {}"),
        ("tests/common/mod.rs", "pub fn dead_in_common() {}"),
        ("tests/suite/main.rs", "mod part;\nfn dead_in_main() {}"),
        ("tests/suite/part.rs", "fn dead_in_part() {}"),
        ("tests/ui/compile_fail.rs", "struct S;\nfn dead_in_fixture() {}\nfn main() {}"),
        ("tests/common/unmounted.rs", "fn dead_in_unmounted() {}"),
    ]);
    let mut uncalled = names_of_kind(&found, DeadCodeKind::Uncalled);
    uncalled.sort();
    assert_eq!(
        uncalled,
        [
            "dead_in_common",
            "dead_in_main",
            "dead_in_part",
            "dead_in_target"
        ]
    );
}

#[test]
fn a_function_an_unknown_attribute_carries_in_test_code_is_a_root() {
    // An attribute macro in test code is most often a test framework's: an
    // alias of `#[test]`, a template that writes tests, a harness. It may call
    // the function, which rustqual does not see.
    let code = r#"
        #[cfg(test)]
        mod tests {
            use tokio::test as maybe_tokio_test;
            #[maybe_tokio_test]
            async fn renamed() {}
            #[apply(template)]
            fn templated(x: u8) {}
            #[cfg_attr(feature = "x", apply(template))]
            fn behind_cfg_attr() {}
            #[inline]
            #[allow(clippy::all)]
            #[cfg(unix)]
            #[must_use]
            fn only_built_ins() -> u8 { 1 }
            #[cfg_attr(unix, inline)]
            fn built_in_behind_cfg_attr() {}
            /// A helper that names where it was called from.
            #[track_caller]
            fn documented_assertion() {}
            impl Plain {
                #[by_macro]
                fn method_of_a_macro() {}
                #[tokio::test]
                async fn method_as_a_test() {}
                fn unused_method() {}
            }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    let mut uncalled = names_of_kind(&found, DeadCodeKind::Uncalled);
    uncalled.sort();
    let expected = [
        "built_in_behind_cfg_attr",
        "documented_assertion",
        "only_built_ins",
        "unused_method",
    ];
    assert_eq!(uncalled, expected);
}

#[test]
fn a_module_or_impl_an_unknown_attribute_carries_in_test_code_holds_roots() {
    // Such a macro may write tests that call what it holds; one that calls
    // nothing (`doc`, `macro_use`, `path`) does not.
    let code = r#"
        #[cfg(test)]
        mod tests {
            #[test_suite]
            mod suite {
                fn written_into_tests() {}
            }
            #[fixtures]
            impl Fixture {
                fn made_by_the_macro() {}
            }
            #[doc(hidden)]
            mod plain {
                fn in_a_plain_module() {}
            }
            #[macro_use]
            mod with_macros {
                fn under_macro_use() {}
            }
            #[path = "elsewhere"]
            mod at_a_path {
                fn under_path() {}
            }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    let mut uncalled = names_of_kind(&found, DeadCodeKind::Uncalled);
    uncalled.sort();
    assert_eq!(
        uncalled,
        ["in_a_plain_module", "under_macro_use", "under_path"]
    );
}

#[test]
fn an_unknown_attribute_in_production_code_is_judged_as_before() {
    let code = r#"
        #[get("/")]
        fn handler() {}
    "#;
    let found = dead_code_warnings(&parse(code));
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["handler"]);
}

#[test]
fn a_strategy_a_proptest_draws_from_is_alive() {
    let code = r#"
        #[cfg(test)]
        mod tests {
            use proptest::prelude::*;
            fn small() -> impl Strategy<Value = u8> { 0..10u8 }
            fn unused_strategy() -> impl Strategy<Value = u8> { 0..10u8 }
            proptest! {
                #[test]
                fn holds(x in small(), y in prop::collection::vec(any::<u8>(), 0..3)) {
                    prop_assert!(x < 10 && y.len() < 3);
                }
            }
        }
    "#;
    let parsed = {
        let mut parsed = parse(code);
        crate::adapters::shared::macro_expansion::expand_test_macros(&mut parsed);
        parsed
    };
    let found = dead_code_warnings(&parsed);
    assert_eq!(
        names_of_kind(&found, DeadCodeKind::Uncalled),
        ["unused_strategy"]
    );
}

#[test]
fn a_function_whose_name_starts_with_an_underscore_is_not_judged() {
    // rustc's convention for "deliberately unused", as DRY-006 has it: a
    // check that only has to compile, in production and test code alike.
    let code = r#"
        fn _assert_send<T: Send>() {}
        fn unused() {}
        #[cfg(test)]
        mod tests {
            #[test]
            fn variance() {
                fn _compiles<'a: 'b, 'b>(x: &'a u8) -> &'b u8 { x }
            }
        }
    "#;
    let found = dead_code_warnings(&parse(code));
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["unused"]);
}
