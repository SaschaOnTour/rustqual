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

#[test]
fn a_test_a_build_without_the_harness_would_need_is_in_no_build() {
    // `cfg(not(test))` drops it in the test build, the harness in the other.
    let (dead, tq) = judged("#[cfg(not(test))] #[test] fn gone() { compute() }\nfn compute() {}");
    assert!(
        names(&dead, &["compute"]) && tq.is_empty(),
        "{dead:?} {tq:?}"
    );
}

#[test]
fn a_cfg_in_a_macro_argument_is_the_macro_s_known_limit() {
    // What a macro does with a `cfg` it is handed is its own business: one
    // may consume the attribute itself (`take!`), so nothing is taken out
    // there. A call behind `cfg(any())` in `assert_eq!` still counts as a
    // call: a missed finding, never a false one.
    let code = "fn compute() -> u8 { if true { 1 } else { 2 } }\nfn main() { compute(); }\n\
                #[test] fn ok() { assert_eq!([#[cfg(any())] compute(), 1], [1]); }";
    let (found, tq) = judged(code);
    assert!(found.is_empty() && tq.is_empty(), "{found:?} {tq:?}");
    let code =
        "#[cfg(test)] mod t {\n    macro_rules! take { (#[cfg(any())] $e:expr) => { $e } }\n    \
                fn helper() -> u8 { 1 }\n    \
                #[test] fn check() { let x = take!(#[cfg(any())] helper()); assert_eq!(x, 1); }\n}";
    let (found, tq) = judged(code);
    assert!(found.is_empty() && tq.is_empty(), "{found:?} {tq:?}");
    // `quote!` writes code for another crate: its `cfg` is that code's.
    let code = "fn helper() {}\nfn main() { let _ = quote!(#[cfg(any())] helper(), x); }\n";
    let names = dead(&[("build.rs", code)]);
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn a_marker_above_code_no_build_has_stays_with_it() {
    // The text is not touched: the marker belongs to `gone`, which no build
    // has, so it is stale, and `actual` is judged on its own.
    for between in ["\n", " "] {
        let code =
            format!("// qual:api\n#[cfg(any())]{between}pub fn gone() {{}}\npub fn actual() {{}}");
        let result = analysed(&[("src/lib.rs", &code)], &[]);
        let stale = result.findings.orphan_suppressions.iter();
        let stale: Vec<usize> = stale.map(|o| o.line).collect();
        assert_eq!(stale, [1], "{code}");
        assert!(names(&dead_in(&result), &["actual"]), "{code}");
    }
}

#[test]
fn marker_text_in_a_string_no_build_has_is_no_marker() {
    let code = "#[cfg(any())]\nconst HELP: &str = \"\n// qual:api\n// qual:allow(dry, duplicate) reason: x\n\";\n\nfn main() {}";
    let result = analysed(&[("src/main.rs", code)], &[]);
    let stale = &result.findings.orphan_suppressions;
    assert!(stale.is_empty(), "{stale:?}");
}

#[test]
fn a_marker_above_code_no_build_has_on_the_line_of_the_next_item_is_its_known_limit() {
    // The item taken out is no item any more: a marker above it reaches the
    // item that starts on its line and silences it (a missed finding).
    let code = "// qual:api\n#[cfg(any())] pub fn gone() {} pub fn actual() {}";
    let result = analysed(&[("src/lib.rs", code)], &[]);
    assert!(result.findings.orphan_suppressions.is_empty());
    assert!(dead_in(&result).is_empty());
}

#[test]
fn the_test_attribute_in_every_spelling_adds_the_test_build() {
    // `#[r#test]`, the prelude path and a `cfg_attr` giving it are the
    // built-in `#[test]`: a build without the harness drops the function.
    let work = "pub fn compute() -> u8 { 1 }\n// qual:api\npub fn work() -> u8 { compute() }\n";
    let helper = "pub fn compute() -> u8 { 1 }\n";
    for attribute in [
        "test",
        "r#test",
        "core::prelude::v1::test",
        "cfg_attr(all(), test)",
    ] {
        let code = format!(
            "{work}#[{attribute}] fn ok() {{ #[cfg(not(test))] compute(); assert!(true); }}"
        );
        let (found, tq) = judged(&code);
        assert!(found.is_empty(), "{attribute}: {found:?}");
        assert!(
            names(&tq, &["NoSut ok", "Untested compute"]),
            "{attribute}: {tq:?}"
        );
        let code = format!("{helper}#[cfg(not(test))] #[{attribute}] fn gone() {{ compute(); }}");
        let (found, tq) = judged(&code);
        assert!(
            names(&found, &["compute"]) && tq.is_empty(),
            "{attribute}: {found:?} {tq:?}"
        );
    }
    // Added where there is no `test`, it takes the function out of every
    // build but the test build, where it is an ordinary function.
    let code = format!("{helper}#[cfg_attr(not(test), test)] fn only() {{ compute(); }}");
    let (found, tq) = judged(&code);
    assert!(
        names(&found, &["compute", "only"]) && tq.is_empty(),
        "{found:?} {tq:?}"
    );
}

#[test]
fn code_no_build_has_is_no_production_line() {
    // A file only a module no build has mounts (a build script's unit tests)
    // and an item no build has count no line.
    let child = "fn a() {}\nfn b() {}\n";
    let lib = "#[cfg(any())]\nmod child;\n#[cfg(any())]\nfn gone() {\n    let x = 1;\n}\npub fn kept() {}\n";
    let result = analysed(&[("src/lib.rs", lib), ("src/child.rs", child)], &[]);
    let lines = |name: &str| {
        let file = result.data.files.iter().find(|f| f.file == name);
        file.expect("a record").production_lines
    };
    assert_eq!((lines("src/lib.rs"), lines("src/child.rs")), (1, 0));
}
