//! What no build has is gone before any dimension looks, as rustc strips
//! it: it calls nothing, is no test and is never dead. Conditions that hold
//! together are read together.

use super::helper_paths::analysed;
use super::test_macro_uses::dead_in;

/// The dead-code findings of one `src/lib.rs`, with the names of the TQ
/// findings after them.
fn judged(code: &str) -> (Vec<String>, Vec<String>) {
    let result = analysed(&[("src/lib.rs", code)], &[]);
    let tq = result.findings.test_quality.iter();
    let tq = tq.map(|f| format!("{:?} {}", f.kind, f.function_name));
    (dead_in(&result), tq.collect())
}

fn names(found: &[String], names: &[&str]) -> bool {
    let named = |name: &&str| found.iter().any(|m| m.contains(name));
    found.len() == names.len() && names.iter().all(named)
}

#[test]
fn code_no_build_has_calls_nothing() {
    // The only caller is in no build: the callee is dead, not untested.
    let (dead, tq) = judged("#[cfg(any())] #[test] fn gone() { compute() }\nfn compute() {}");
    assert!(
        names(&dead, &["compute"]) && tq.is_empty(),
        "{dead:?} {tq:?}"
    );
    // It tests nothing either, wherever the condition stands.
    for code in [
        "#[cfg(any())] #[test] fn gone() { compute() }\nfn compute() {}\n// qual:api\npub fn work() { compute() }",
        "#[cfg(any())] mod t { #[test] fn gone() { crate::compute() } } fn compute() {}\n// qual:api\npub fn work() { compute() }",
        "#[cfg(test)] mod t { #[cfg(any())] #[test] fn gone() { crate::compute() } } fn compute() {}\n// qual:api\npub fn work() { compute() }",
    ] {
        let (dead, tq) = judged(code);
        let untested = tq.len() == 1 && tq[0].ends_with(" compute");
        assert!(dead.is_empty() && untested, "{code}: {dead:?} {tq:?}");
    }
    // It builds no type, reads no field, calls no helper of a test module,
    // includes nothing.
    for (code, dead_ones) in [
        (
            "#[cfg(any())] #[test] fn gone() { let v = Data { x: 1 }; assert!(v.x > 0) } struct Data { x: u8 }",
            &["Data"][..],
        ),
        (
            "#[cfg(test)] mod t { #[cfg(any())] #[test] fn gone() { helper() } fn helper() {} }",
            &["helper"],
        ),
        (
            "#[cfg(test)] mod t { #[cfg(any())] #[test] fn gone() { include!(\"a.inc\"); } fn orphan() {} }",
            &["orphan"],
        ),
    ] {
        let (dead, _) = judged(code);
        assert!(names(&dead, dead_ones), "{code}: {dead:?}");
    }
}

#[test]
fn what_only_rustdoc_compiles_is_in_no_build() {
    // `doc` and `doctest` hold in no compiled build.
    let (dead, _) = judged("#[cfg(doctest)] pub struct ReadmeDoctests;\n#[cfg(doc)] fn shown() { helper() }\nfn helper() {}");
    assert!(names(&dead, &["helper"]), "{dead:?}");
}

#[test]
fn a_lint_level_is_needed_only_where_the_item_is() {
    // rustc warns in no build: the item is only where the `allow` is.
    for code in [
        "#[cfg(not(test))] #[cfg_attr(not(test), allow(dead_code))] fn foo() {}",
        "#[cfg(feature = \"x\")] #[cfg_attr(feature = \"x\", allow(dead_code))] fn foo() {}",
        "#[cfg(feature = \"x\")] mod m { #[cfg_attr(feature = \"x\", allow(dead_code))] struct Bar; }",
        "#[cfg(unix)] #[cfg_attr(target_family = \"unix\", allow(dead_code))] fn foo() {}",
    ] {
        let (dead, _) = judged(code);
        assert!(dead.is_empty(), "{code}: {dead:?}");
    }
    // Where the item is without it, it is dead.
    let (dead, _) = judged(
        "#[cfg(feature = \"x\")] #[cfg_attr(feature = \"y\", allow(dead_code))] fn foo() {}",
    );
    assert!(names(&dead, &["foo"]), "{dead:?}");
}

#[test]
fn an_item_and_its_test_attribute_in_builds_apart_is_no_test() {
    // Never a test: no TQ finding for it; an ordinary function nothing
    // calls, where rustc warns.
    for code in [
        "#[cfg(not(test))] #[cfg_attr(test, test)] fn unused() {}",
        "#[cfg(test)] #[cfg_attr(not(test), test)] fn unused() {}",
        "#[cfg(test)] mod m { #[cfg_attr(not(test), test)] fn unused() {} }",
    ] {
        let (dead, tq) = judged(code);
        assert!(
            tq.is_empty() && names(&dead, &["unused"]),
            "{code}: {dead:?} {tq:?}"
        );
    }
}

#[test]
fn a_test_attribute_behind_an_open_condition_leaves_production_calls() {
    // With `unused` off, `check` is an ordinary function `main` calls.
    let files = [
        (
            "src/lib.rs",
            "#[cfg_attr(feature = \"unused\", test)] pub fn check() { helper() } fn helper() {}",
        ),
        ("src/main.rs", "fn main() { probe::check() }"),
    ];
    let result = analysed(&files, &[]);
    assert_eq!(dead_in(&result), Vec::<String>::new());
}

#[test]
fn what_a_test_build_runs_as_a_test_includes_is_test_code() {
    // `t` is a test in the test build, where `a.inc` calls `helper`.
    let (dead, _) = judged(
        "#[cfg_attr(test, test)] fn t() { include!(\"a.inc\"); }\n#[cfg(test)] fn helper() {}",
    );
    assert!(dead.is_empty(), "{dead:?}");
}

/// The dead-code findings of `files`, sorted.
fn dead(files: &[(&str, &str)]) -> Vec<String> {
    dead_in(&analysed(files, &[]))
}

#[test]
fn a_file_only_a_mod_no_build_has_mounts_is_in_no_build() {
    let files = [
        (
            "src/lib.rs",
            "#[cfg(any())] mod old;\n#[cfg(doctest)] mod readme;",
        ),
        ("src/old.rs", "fn gone() {} struct Ghost;"),
        ("src/readme.rs", "fn example() {}"),
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
}

#[test]
fn each_way_a_mod_names_its_file_is_taken_in_its_builds_alone() {
    // `real.rs` is mounted without `test` only, where the `allow` is.
    let files = [
        (
            "src/lib.rs",
            "#[cfg_attr(test, path = \"mock.rs\")] #[cfg_attr(not(test), allow(dead_code))] mod real;",
        ),
        ("src/real.rs", "fn foo() {} struct Bar;"),
        ("src/mock.rs", "fn backup() {}"),
    ];
    assert!(names(&dead(&files), &["backup"]), "{:?}", dead(&files));
    // Two mounts of one file, each excused in the builds it is in.
    let files = [
        (
            "src/lib.rs",
            "#[cfg(test)] #[cfg_attr(test, allow(dead_code))] #[path = \"shared.rs\"] mod t;\n#[cfg(not(test))] #[cfg_attr(not(test), allow(dead_code))] #[path = \"shared.rs\"] mod prod;",
        ),
        ("src/shared.rs", "fn foo() {} struct Bar;"),
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
}

#[test]
fn a_lint_level_reaches_a_file_in_the_builds_that_mount_it() {
    let mounted = "#[cfg(not(feature = \"std\"))] mod fallback;";
    let files = |allow: &'static str| {
        [
            ("src/lib.rs", format!("{allow}\n{mounted}")),
            (
                "src/fallback.rs",
                "fn unused() {} struct Ghost;".to_string(),
            ),
        ]
    };
    for (allow, expected) in [
        (
            "#![cfg_attr(not(feature = \"std\"), allow(dead_code))]",
            &[][..],
        ),
        (
            "#![cfg_attr(feature = \"std\", allow(dead_code))]",
            &["unused", "Ghost"][..],
        ),
    ] {
        let owned = files(allow);
        let borrowed: Vec<(&str, &str)> = owned.iter().map(|(p, c)| (*p, c.as_str())).collect();
        let found = dead(&borrowed);
        assert!(names(&found, expected), "{allow}: {found:?}");
    }
}

#[test]
fn what_no_build_has_in_a_body_calls_nothing() {
    // A function, a statement, an expression a body holds in no build.
    for code in [
        "// qual:api\npub fn outer() { #[cfg(any())] fn gone() { compute() } }\nfn compute() {}",
        "// qual:api\npub fn outer() { #[cfg(any())] compute(); }\nfn compute() {}",
        "// qual:api\npub fn outer() { let _v = [#[cfg(any())] compute()]; }\nfn compute() {}",
        "// qual:api\npub fn outer() { match 1 { #[cfg(any())] _ => compute(), _ => {} } }\nfn compute() {}",
    ] {
        let (dead, tq) = judged(code);
        assert!(names(&dead, &["compute"]) && tq.is_empty(), "{code}: {dead:?} {tq:?}");
    }
}

#[test]
fn a_marker_above_code_no_build_has_says_so() {
    let result = analysed(
        &[(
            "src/lib.rs",
            "// qual:api\n#[cfg(doc)] pub fn documented() {}",
        )],
        &[],
    );
    let reasons: Vec<String> = result
        .findings
        .orphan_suppressions
        .iter()
        .filter_map(|o| o.reason.clone())
        .collect();
    assert!(
        reasons.len() == 1 && reasons[0].contains("no build compiles"),
        "{reasons:?}"
    );
}
