//! A file's modules lie where the way it is mounted says, and a `#[path]`
//! counts in every build and spelling it is taken in.

use super::helper_paths::analysed;
use super::test_macro_uses::dead_in;

/// The messages of the dead-code findings of `files`, sorted.
fn dead(files: &[(&str, &str)]) -> Vec<String> {
    dead_in(&analysed(files, &[]))
}

/// The message of a function nothing calls.
fn uncalled(name: &str) -> String {
    format!("dead code: {name} — never called; consider removing")
}

#[test]
fn a_file_mounted_two_ways_compiles_the_modules_of_each() {
    let files = [
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "mod dir;\n#[path = \"dir/load.rs\"]\nmod second;\n#[test] fn check() { second::use_it(); dir::load::use_it(); }",
        ),
        ("tests/dir/mod.rs", "pub mod load;"),
        ("tests/dir/load.rs", "mod extra;\npub fn use_it() { extra::ok() }"),
        ("tests/dir/extra.rs", "pub fn ok() {}\nfn unused_sibling() {}"),
        ("tests/dir/load/extra.rs", "pub fn ok() {}\nfn unused_child() {}"),
    ];
    assert_eq!(
        dead(&files),
        [uncalled("unused_child"), uncalled("unused_sibling")]
    );
}

#[test]
fn a_path_inside_a_file_a_path_loads_starts_from_where_that_keeps_its_modules() {
    let files = [
        ("src/lib.rs", ""),
        ("tests/it.rs", "#[path = \"dir/load.rs\"]\nmod a;"),
        (
            "tests/dir/load.rs",
            "mod nested {\n    #[path = \"second.rs\"]\n    mod child;\n}",
        ),
        ("tests/dir/nested/second.rs", "mod extra;"),
        ("tests/dir/nested/extra.rs", "fn unused_sibling() {}"),
    ];
    assert_eq!(dead(&files), [uncalled("unused_sibling")]);
}

#[test]
fn a_path_behind_a_cfg_attr_or_written_raw_is_taken() {
    let support = ("tests/support/mod.rs", "fn unused() {}\nstruct Ghost;");
    for mount in [
        "#[cfg(test)]\n#[path = \"../tests/support/mod.rs\"]\nmod s;",
        "#[cfg(test)]\n#[cfg_attr(test, path = \"../tests/support/mod.rs\")]\nmod s;",
        "#[cfg(test)]\n#[r#path = \"../tests/support/mod.rs\"]\nmod s;",
    ] {
        let found = dead(&[("src/lib.rs", mount), support]);
        let ghost = "dead struct: Ghost — struct `Ghost` is never used; consider removing";
        assert_eq!(found, [uncalled("unused"), ghost.to_string()], "{mount}");
    }
}

#[test]
fn an_inline_module_keeps_its_name_where_its_path_depends_on_an_open_condition() {
    let lib = "#[cfg(test)]\n#[cfg_attr(feature = \"x\", path = \"alt\")]\nmod inner {\n    mod child;\n    #[test] fn t() { child::help(); }\n}";
    let child = ("src/inner/child.rs", "pub fn help() {}\npub fn unused() {}");
    assert_eq!(dead(&[("src/lib.rs", lib), child]), [uncalled("unused")]);
}

#[test]
fn a_lint_level_reaches_the_modules_of_its_own_mount_only() {
    let files = [
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "#[allow(dead_code)]\n#[path = \"dir/load.rs\"]\nmod first;\nmod dir;",
        ),
        ("tests/dir/mod.rs", "mod load;"),
        ("tests/dir/load.rs", "mod extra;"),
        // Only the mount the lint excuses compiles this one.
        ("tests/dir/extra.rs", "fn excused() {}"),
        ("tests/dir/load/extra.rs", "fn reported() {}"),
    ];
    assert_eq!(dead(&files), [uncalled("reported")]);
}

#[test]
fn a_file_mounted_two_ways_is_read_with_an_index_as_without() {
    use crate::adapters::analyzers::dry::tests::resolved::indexed::indexed;
    use crate::app::pipeline::run_analysis;
    use crate::config::Config;
    use std::sync::Arc;
    // The index takes `extra::ok` in `load.rs` for one of its mounts only.
    let code = indexed(&[
        ("b/src/lib.rs", ""),
        (
            "b/tests/it.rs",
            "mod dir;\n#[path = \"dir/load.rs\"]\nmod second;\n#[test] fn ‹+check@b›() { second::‹use_it@b›(); dir::load::‹use_it@b›(); }",
        ),
        ("b/tests/dir/mod.rs", "pub mod load;"),
        ("b/tests/dir/load.rs", "mod extra;\npub fn ‹+use_it@b›() { extra::‹ok=dir/load/extra/ok().@b›() }"),
        ("b/tests/dir/extra.rs", "pub fn ‹+ok=second/extra/ok().@b›() {}"),
        ("b/tests/dir/load/extra.rs", "pub fn ‹+ok=dir/load/extra/ok().@b›() {}"),
    ]);
    let mut config = Config::default();
    config.index = Some(Arc::new(code.index));
    assert_eq!(
        dead_in(&run_analysis(code.parsed, &config)),
        Vec::<String>::new()
    );
}

#[test]
fn a_file_every_mount_excuses_is_excused() {
    let load = ("tests/dir/load.rs", "fn unused() {}\nstruct Ghost;");
    let twice = "#[allow(dead_code)]\n#[path = \"dir/load.rs\"]\nmod first;\n#[allow(dead_code)]\n#[path = \"dir/load.rs\"]\nmod second;";
    assert_eq!(
        dead(&[("src/lib.rs", ""), ("tests/it.rs", twice), load]),
        Vec::<String>::new()
    );
    let common = (
        "tests/common/mod.rs",
        "pub fn unused() {}\npub struct Ghost;",
    );
    let mount = "#[allow(dead_code)]\nmod common;";
    let files = [
        ("src/lib.rs", ""),
        ("tests/a.rs", mount),
        ("tests/b.rs", mount),
        ("tests/c.rs", ""),
        common,
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
}

#[test]
fn a_binary_root_only_another_package_mounts_is_test_code_known_limit() {
    // Without `cargo metadata`, rustqual cannot tell this from a fixture
    // package another package's test mounts: `real` is reported as
    // test-only. With it, `app` is a listed package and its binary a target
    // (`cargo_targets::a_binary_another_package_mounts_is_a_target`).
    let files = [
        ("app/src/lib.rs", "pub fn real() {}"),
        ("app/src/main.rs", "mod cli;\nfn main() { cli::run(); app::real() }"),
        ("app/src/cli.rs", "pub fn run() {}"),
        ("it/src/lib.rs", ""),
        (
            "it/tests/t.rs",
            "#[allow(dead_code)]\n#[path = \"../../app/src/main.rs\"]\nmod app_main;\n#[test] fn t() { app::real() }",
        ),
    ];
    let found = dead(&files);
    assert!(found.len() == 1 && found[0].contains("real"), "{found:?}");
}

#[test]
fn an_inline_path_in_a_file_of_its_own_name_starts_from_the_files_directory() {
    // rustc: `#[path]` on an inline block joins the directory the file's
    // modules would be in without its name, `src/gen`, not `src/foo/gen`.
    let lib = ("src/lib.rs", "mod foo;");
    let foo = "#[allow(dead_code)]\n#[path = \"gen\"]\nmod generated { mod tables; }";
    let tables = ("src/gen/tables.rs", "pub fn lookup() {}");
    assert_eq!(
        dead(&[lib, ("src/foo.rs", foo), tables]),
        Vec::<String>::new()
    );
    let foo = "#[cfg(test)]\n#[path = \"support\"]\nmod t { mod helpers;\n#[test] fn check() { helpers::help(); } }";
    let helpers = (
        "src/support/helpers.rs",
        "pub fn help() { assert_eq!(1 + 1, 2); }\npub fn unused() {}",
    );
    assert_eq!(
        dead(&[lib, ("src/foo.rs", foo), helpers]),
        [uncalled("unused")]
    );
}

#[test]
fn an_inline_module_a_test_build_gives_a_path_holds_the_modules_of_each_build() {
    let lib = "#[cfg_attr(test, path = \"mock\")]\nmod backend { pub(crate) mod imp;\n// qual:api\npub fn go() { imp::run() } }\npub use backend::go;\n#[cfg(test)] mod tests { #[test] fn t() { crate::backend::imp::seed(); crate::go(); } }";
    let real = ("src/backend/imp.rs", "pub fn run() {}");
    let mock = (
        "src/mock/imp.rs",
        "pub fn run() {}\npub fn seed() { assert_eq!(1 + 1, 2); }\npub fn unused() {}",
    );
    assert_eq!(
        dead(&[("src/lib.rs", lib), real, mock]),
        [uncalled("unused")]
    );
}

#[test]
fn only_the_first_path_that_certainly_applies_names_the_file() {
    // rustc takes the first `path` and warns that the second is unused.
    let lib = "#[path = \"a.rs\"]\n#[path = \"b.rs\"]\nmod x;\n// qual:api\npub fn api() -> u8 { x::one() }\n#[cfg(test)]\n#[path = \"b.rs\"]\nmod t;";
    let a = ("src/a.rs", "pub fn one() -> u8 { 1 }");
    let b = (
        "src/b.rs",
        "fn helper() -> u8 { 1 }\n#[test]\nfn checks() { assert_eq!(super::api(), helper()); }",
    );
    assert_eq!(dead(&[("src/lib.rs", lib), a, b]), Vec::<String>::new());
    let lib = "#[path = \"c\"]\n#[cfg_attr(not(test), path = \"d\")]\nmod blk { mod y; }\n#[cfg(test)]\n#[path = \"d\"]\nmod t { mod y; }";
    let c = ("src/c/y.rs", "pub fn unused() {}");
    let d = (
        "src/d/y.rs",
        "fn helper() {}\n#[test]\nfn checks() { helper(); }",
    );
    assert_eq!(dead(&[("src/lib.rs", lib), c, d]), [uncalled("unused")]);
}

#[test]
fn the_first_path_of_one_cfg_attr_names_the_file() {
    let it = "#[cfg_attr(test, path = \"dir/a.rs\", path = \"dir/b.rs\")]\nmod demo;";
    let files = [
        ("src/lib.rs", ""),
        ("tests/it.rs", it),
        ("tests/dir/a.rs", "fn unused_a() {}"),
        ("tests/dir/b.rs", "fn unused_b() {}"),
    ];
    assert_eq!(dead(&files), [uncalled("unused_a")]);
}

#[test]
fn a_crate_root_mounted_as_a_module_keeps_its_modules_where_each_puts_them() {
    // As its own target `tests/common.rs` mounts `tests/child.rs`; as the
    // module `common` of `tests/it.rs`, `tests/common/child.rs`.
    let files = [
        ("src/lib.rs", ""),
        (
            "tests/it.rs",
            "mod common;\n#[test] fn go() { assert_eq!(common::call(), 1); }",
        ),
        (
            "tests/common.rs",
            "mod child; pub fn call() -> u8 { child::ok() }",
        ),
        ("tests/child.rs", "pub fn ok() -> u8 { 2 }"),
        (
            "tests/common/child.rs",
            "pub fn ok() -> u8 { 1 } fn missed() {}",
        ),
    ];
    let found = dead_in(&analysed(&files, &[]));
    assert!(found.len() == 1 && found[0].contains("missed"), "{found:?}");
    // A `lib.rs` a `mod lib;` mounts is a module like any other.
    let files = [
        ("src/lib.rs", ""),
        ("tests/it.rs", "mod dir;"),
        ("tests/dir/mod.rs", "mod lib;"),
        ("tests/dir/lib.rs", "mod code;"),
        ("tests/dir/lib/code.rs", "fn missed() {}"),
    ];
    let found = dead_in(&analysed(&files, &[]));
    assert!(found.len() == 1 && found[0].contains("missed"), "{found:?}");
}

#[test]
fn a_test_target_builds_what_its_own_build_mounts_at_its_own_level() {
    for (files, expected) in [
        // rustc warns when it builds `tests/common.rs` on its own: the
        // `allow` of `tests/it.rs` does not reach that build.
        (
            &[
                ("src/lib.rs", ""),
                ("tests/it.rs", "#[allow(dead_code)] mod common;"),
                (
                    "tests/common.rs",
                    "#[path = \"shared/child.rs\"] mod child;",
                ),
                ("tests/shared/child.rs", "fn unused() {} struct Ghost;"),
            ][..],
            &["unused", "Ghost"][..],
        ),
        // `tests/common/mod.rs` is mounted by no build of `tests/it.rs`.
        (
            &[
                ("src/lib.rs", ""),
                (
                    "tests/it.rs",
                    "#[cfg_attr(test, path = \"dir/real.rs\")] mod common;",
                ),
                ("tests/dir/real.rs", "fn orphan() {}"),
                ("tests/common/mod.rs", "fn ghost() {}"),
            ],
            &["orphan"],
        ),
    ] {
        let found = dead(files);
        let named = |name: &&str| found.iter().any(|m| m.contains(name));
        let all = found.len() == expected.len() && expected.iter().all(named);
        assert!(all, "{files:?}: {found:?}");
    }
}

#[test]
fn a_file_a_mod_names_is_reached_through_it_whatever_the_order() {
    // `fs/mod.rs` is mounted by a macro, so it stands alone; `fs/mocks.rs`,
    // sorted before it, is its test module all the same.
    let files = [
        ("src/lib.rs", "cfg_fs! { pub mod fs; }"),
        (
            "src/fs/mod.rs",
            "#[cfg(test)] mod mocks;\n#[cfg(test)] mod tests { #[test] fn t() { super::mocks::run_one(); } }",
        ),
        ("src/fs/mocks.rs", "pub(super) fn run_one() {}"),
    ];
    assert_eq!(dead(&files), Vec::<String>::new());
}
