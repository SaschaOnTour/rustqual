//! A `dead_code` lint level excuses a declaration where it holds in every
//! build the declaration is in: test code is in the test build alone, so a
//! `cfg_attr(test, allow(dead_code))` excuses it, production code in both.

use super::helper_paths::analysed;
use super::test_macro_uses::dead_in;

/// The messages of the dead-code findings of `files`, sorted.
fn dead(files: &[(&str, &str)]) -> Vec<String> {
    dead_in(&analysed(files, &[]))
}

fn about(found: &[String], names: &[&str]) -> bool {
    let named = |name: &&str| found.iter().any(|m| m.contains(name));
    found.len() == names.len() && names.iter().all(named)
}

#[test]
fn a_lint_level_test_code_is_built_under_excuses_it() {
    for code in [
        "#[cfg(test)] mod t { #[cfg_attr(test, allow(dead_code))] fn spare() {} #[cfg_attr(test, allow(dead_code))] struct Z; }",
        "#[cfg(test)] mod t { #[r#allow(dead_code)] fn spare() {} #[r#allow(dead_code)] struct Z; }",
        "#[cfg(test)] mod t { #[allow(r#dead_code)] fn spare() {} #[allow(r#dead_code)] struct Z; }",
        "#[cfg_attr(test, allow(dead_code))] #[cfg(test)] mod t { fn spare() {} struct Z; }",
        "#[test] fn work() { #[allow(dead_code)] { fn spare() {} struct Z; } assert_eq!(2, 2); }",
    ] {
        let found = dead(&[("src/lib.rs", code)]);
        assert!(found.is_empty(), "{code}: {found:?}");
    }
    let files = [
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "#[cfg_attr(test, allow(dead_code))] mod t { pub mod shared; }",
        ),
        ("tests/t/shared.rs", "fn unused() {} struct Ghost;"),
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
}

#[test]
fn a_lint_level_one_build_of_the_code_lacks_excuses_nothing() {
    // Not in the test build, which is all test code is in.
    let code = "#[cfg(test)] mod t { #[cfg_attr(not(test), allow(dead_code))] fn spare() {} #[cfg_attr(not(test), allow(dead_code))] struct Z; }";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare", "Z"]));
    // Production code is in both builds.
    let code = "#[cfg_attr(test, allow(dead_code))] fn spare() {}\n#[cfg_attr(test, allow(dead_code))] struct Z;";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare", "Z"]));
    // Nested conditions hold together or not at all.
    let code = "#[cfg(test)] mod t { #[cfg_attr(test, cfg_attr(not(test), allow(dead_code)))] fn spare() {} }";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare"]));
}

#[test]
fn a_file_mounted_twice_is_excused_only_where_every_mount_excuses_it() {
    // rustc warns in the module without the `allow`; no unrelated file may
    // change the answer.
    let mounts = "#[allow(dead_code)] #[path = \"dir/load.rs\"] mod first;\n#[path = \"dir/load.rs\"] mod second;";
    for extra in [
        None,
        Some(("src/abc.rs", "pub fn z() {}")),
        Some(("src/def.rs", "")),
    ] {
        let mut files = vec![
            ("src/lib.rs", ""),
            ("tests/it.rs", mounts),
            ("tests/dir/load.rs", "fn unused() {}"),
        ];
        files.extend(extra);
        let found = dead(&files);
        assert!(
            found.iter().any(|m| m.contains("unused")),
            "{extra:?}: {found:?}"
        );
    }
}

#[test]
fn a_test_no_build_runs_is_no_test() {
    // Nested conditions that never hold together, and a test no build has.
    let result = analysed(
        &[(
            "src/lib.rs",
            "#[cfg_attr(test, cfg_attr(not(test), test))] pub fn compute() {}",
        )],
        &[],
    );
    let tq: Vec<_> = result
        .findings
        .test_quality
        .iter()
        .map(|f| f.kind)
        .collect();
    assert!(tq.is_empty(), "{tq:?}");
    let code = "pub fn compute() {}\n// qual:api\npub fn work() { compute() }\n#[cfg(any())] #[test] fn unused() { compute() }";
    let result = analysed(&[("src/lib.rs", code)], &[]);
    let untested: Vec<&str> = result
        .findings
        .test_quality
        .iter()
        .map(|f| f.function_name.as_str())
        .collect();
    assert!(untested.contains(&"compute"), "{untested:?}");
}

#[test]
fn a_function_only_a_test_build_makes_a_test_is_production_code_too() {
    let files = [
        (
            "src/lib.rs",
            "#[cfg_attr(test, test)] pub fn check() { helper() }\nfn helper() {}",
        ),
        ("src/main.rs", "fn main() { probe::check() }"),
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
    // The test harness runs it: it is tested.
    let result = analysed(&files, &[]);
    let tq: Vec<_> = result
        .findings
        .test_quality
        .iter()
        .map(|f| &f.function_name)
        .collect();
    assert!(tq.is_empty(), "{tq:?}");
}

#[test]
fn a_test_whose_attribute_depends_on_an_open_condition_is_test_code() {
    let library = "// qual:api\npub fn add(a: u32, b: u32) -> u32 { a + b }\n";
    for test in [
        "mod tests {\n    #[cfg_attr(not(target_arch = \"wasm32\"), test)]\n    #[cfg_attr(target_arch = \"wasm32\", wasm_bindgen_test::wasm_bindgen_test)]\n    fn adds() { let got = super::add(4096, 17); if got != 4113 { panic!(\"wrong\"); } }\n}",
        "#[cfg_attr(feature = \"tok\", test)]\n#[cfg_attr(not(feature = \"tok\"), test)]\nfn adds() { assert_eq!(add(4096, 17), 4113); }",
    ] {
        let code = format!("{library}{test}");
        let result = analysed(&[("src/lib.rs", code.as_str())], &[]);
        assert_eq!(result.summary.total_findings(), 0, "{test}: {:?}", dead_in(&result));
    }
    // A test only a test build has runs all the same: it is no dead code.
    let only = "#[cfg_attr(test, test)]\nfn only_test() { assert_eq!(1 + 1, 2); }";
    assert_eq!(dead(&[("src/lib.rs", only)]), Vec::<String>::new());
}

#[test]
fn a_lint_level_for_the_test_build_excuses_every_kind_of_test_code() {
    let test_mod = |inner: &str| format!("#[cfg(test)] mod t {{ {inner} }}");
    for (excused, reported) in [
        (
            "pub struct S { #[cfg_attr(test, allow(dead_code))] n: u8 } #[test] fn f() { let _ = S { n: 1 }; }",
            "pub struct S { n: u8 } #[test] fn f() { let _ = S { n: 1 }; }",
        ),
        (
            "pub struct S; impl S { #[cfg_attr(test, allow(dead_code))] fn spare() {} } #[test] fn f() { let _ = S; }",
            "pub struct S; impl S { fn spare() {} } #[test] fn f() { let _ = S; }",
        ),
        (
            "pub struct S; #[cfg_attr(test, allow(dead_code))] impl S { fn spare() {} } #[test] fn f() { let _ = S; }",
            "pub struct S; impl S { fn spare() {} } #[test] fn f() { let _ = S; }",
        ),
        (
            "pub enum E { A, #[cfg_attr(test, allow(dead_code))] B { n: u8 } } #[test] fn f() { let _ = E::A; }",
            "pub enum E { A, B { n: u8 } } #[test] fn f() { let _ = E::A; }",
        ),
    ] {
        let found = dead(&[("src/lib.rs", &test_mod(excused))]);
        assert!(found.is_empty(), "{excused}: {found:?}");
        let found = dead(&[("src/lib.rs", &test_mod(reported))]);
        assert!(!found.is_empty(), "{reported}");
    }
    for (path, mount) in [
        ("src/helpers.rs", "#[cfg(test)] mod helpers;"),
        (
            "src/helpers.rs",
            "#[cfg(test)] #[cfg_attr(test, allow(dead_code))] mod helpers;",
        ),
    ] {
        let inner = match mount.contains("allow") {
            true => "fn unused() {} struct Ghost;",
            false => "#![cfg_attr(test, allow(dead_code))] fn unused() {} struct Ghost;",
        };
        let found = dead(&[("src/lib.rs", mount), (path, inner)]);
        assert!(found.is_empty(), "{mount}: {found:?}");
        let bare = dead(&[
            ("src/lib.rs", mount),
            (path, "fn unused() {} struct Ghost;"),
        ]);
        assert_eq!(
            bare.is_empty(),
            mount.contains("allow"),
            "{mount}: {bare:?}"
        );
    }
    let inner = "#![cfg_attr(test, allow(dead_code))] fn unused() {} struct Ghost;";
    let found = dead(&[("src/lib.rs", ""), ("tests/it.rs", inner)]);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_lint_level_behind_an_open_condition_excuses_only_where_it_holds_in_every_build() {
    // Without the feature rustc warns about both.
    let code =
        "#[cfg(test)] mod t { #[cfg_attr(feature = \"x\", allow(dead_code))] fn spare() {} }";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare"]));
    // The test build has it; a build without tests does not.
    let code = "#[cfg_attr(any(test, feature = \"x\"), allow(dead_code))] fn spare() {}\n#[cfg(test)] mod t { #[cfg_attr(any(test, feature = \"x\"), allow(dead_code))] fn helper() {} }";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare"]));
}

#[test]
fn the_attributes_of_one_cfg_attr_apply_in_their_order() {
    // rustc: the later lint level wins, as for attributes written one by one.
    let code = |levels: &str| {
        format!("#[cfg(test)] mod t {{ #[cfg_attr(test, {levels})] fn spare() {{}} #[cfg_attr(test, {levels})] struct Ghost; }}")
    };
    let found = dead(&[("src/lib.rs", &code("warn(dead_code), allow(dead_code)"))]);
    assert!(found.is_empty(), "{found:?}");
    let found = dead(&[("src/lib.rs", &code("allow(dead_code), warn(dead_code)"))]);
    assert!(about(&found, &["spare", "Ghost"]), "{found:?}");
}

#[test]
fn a_lint_attribute_written_raw_calls_nothing() {
    let code = "#[cfg(test)] mod t { #[r#allow(unused_variables)] fn spare() {} #[r#allow(unused_variables)] struct Ghost; }";
    assert!(about(&dead(&[("src/lib.rs", code)]), &["spare", "Ghost"]));
}
