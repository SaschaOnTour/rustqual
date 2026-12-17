use super::*;

#[test]
fn an_impl_in_a_path_mapped_child_module_is_at_home() {
    // `#[path = "types.rs"] mod a` makes `types.rs` module `a`, and its child
    // `impls.rs` module `a::impls`. Type and impl sit in `a`; comparing file
    // names reported the impl as orphaned. OI now asks the module tree.
    let w = detect_multi(&[
        ("src/lib.rs", "#[path = \"types.rs\"] mod a;"),
        (
            "src/types.rs",
            "pub struct Thing;\n#[path = \"impls.rs\"] mod impls;",
        ),
        ("src/impls.rs", "impl super::Thing { fn f(&self) {} }"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn a_namesake_in_another_crate_is_no_candidate() {
    // An inherent impl can only be for a type of its own crate. With the
    // type declared only in other crates, the impl's type is one the analysis
    // did not see (a macro, a build script) — no verdict, not an orphan.
    let w = detect_multi(&[
        ("a/src/lib.rs", "pub struct Thing;"),
        ("b/src/lib.rs", "impl Thing { pub fn f(&self) {} }"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn a_file_mounted_twice_is_at_home_in_either_module() {
    // `shared.rs` is module `a` and module `b` at once (`#[path]` twice), so
    // it has two logical places; keeping one picked it by hash order and OI
    // came and went from run to run.
    let files = [
        (
            "src/lib.rs",
            "#[path = \"shared.rs\"] mod a;\n#[path = \"shared.rs\"] mod b;",
        ),
        (
            "src/shared.rs",
            "pub struct Thing;\n#[path = \"impls.rs\"] mod impls;",
        ),
        ("src/impls.rs", "impl super::Thing { fn f(&self) {} }"),
    ];
    for _ in 0..20 {
        let w = detect_multi(&files);
        assert!(w.is_empty(), "{w:?}");
    }
}

const IMPLS_AT_HOME_IN_THE_MODULE_TREE: &[&[(&str, &str)]] = &[
    &[
        ("src/lib.rs", "mod a { pub struct Thing; mod impls; }"),
        ("src/a/impls.rs", "impl super::Thing { fn f(&self) {} }"),
    ],
    &[
        (
            "src/lib.rs",
            "#[path = \"shared.rs\"] mod a;\nmod b { #[path = \"../shared.rs\"] pub mod c; mod impls; }",
        ),
        ("src/shared.rs", "pub struct Thing;"),
        ("src/b/impls.rs", "impl super::c::Thing { fn f(&self) {} }"),
    ],];

#[test]
fn an_impl_is_at_home_wherever_the_module_tree_puts_it() {
    // A file is at home at every logical place the module tree gives it: an
    // inline `mod a` in lib.rs is module `a` for the child file `a/impls.rs`,
    // and a file mounted as `a` and as `b::c` is in `a` and in `b`. Giving
    // each file one place reported correct impls as orphaned.
    assert_no_oi(IMPLS_AT_HOME_IN_THE_MODULE_TREE);
}

#[test]
fn a_module_declared_twice_under_exclusive_cfgs_is_at_home_in_both() {
    // `mod a` exists twice, under `cfg(unix)` and `cfg(not(unix))`, each
    // pulling in its own file. The module tree kept the first file per module
    // only, so the verdict flipped with the declaration order.
    for lib in [
        "#[cfg(unix)]\n#[path = \"live.rs\"]\nmod a;\n#[cfg(not(unix))]\n#[path = \"other.rs\"]\nmod a;",
        "#[cfg(not(unix))]\n#[path = \"other.rs\"]\nmod a;\n#[cfg(unix)]\n#[path = \"live.rs\"]\nmod a;",
    ] {
        let w = detect_multi(&[
            ("src/lib.rs", lib),
            ("src/live.rs", "pub struct Thing;\n#[path = \"impls.rs\"] mod impls;"),
            ("src/other.rs", "pub struct Other;"),
            ("src/impls.rs", "impl super::Thing { fn f(&self) {} }"),
        ]);
        assert!(w.is_empty(), "{lib}: {w:?}");
    }
}

#[test]
fn a_raw_identifier_module_resolves_to_its_plain_file_name() {
    // `mod r#type` lives in `type.rs` / `type/`, not `r#type…`; missing it
    // left the child file unplaced and OI compared file names.
    let w = detect_multi(&[
        ("src/lib.rs", "mod r#type { pub struct Thing; mod impls; }"),
        ("src/type/impls.rs", "impl super::Thing { fn f(&self) {} }"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn a_file_the_module_tree_cannot_place_gets_no_verdict() {
    // `cfg_attr(unix, path = "types.rs")` picks the file conditionally; the
    // walk cannot follow it, so neither the type's file nor the impl's is
    // placed. Falling back to comparing file names reported a correct impl;
    // once the tree knows the crate, an unplaced file means no verdict.
    let w = detect_multi(&[
        (
            "src/lib.rs",
            "#[cfg_attr(unix, path = \"types.rs\")]\nmod a;",
        ),
        (
            "src/types.rs",
            "pub struct Thing;\n#[path = \"impls.rs\"] mod impls;",
        ),
        ("src/impls.rs", "impl super::Thing { fn f(&self) {} }"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}
