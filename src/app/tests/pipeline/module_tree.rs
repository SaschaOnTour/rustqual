//! Leaf reclassification reads a module from the module tree, crate by
//! crate: what a path names there excuses or keeps a call.

use super::violations_in;

/// A file `taken` that calls `f` with logic around it.
fn caller(name: &str, call: &str) -> String {
    format!("// qual:api\npub fn {name}(x: u8) -> u8 {{ if x > 3 {{ return 0; }} {call} }}\n")
}

/// A function `f` that violates: logic and a call of itself.
fn violating(f: &str) -> String {
    format!("pub fn {f}(x: u8) -> u8 {{ if x > 1 {{ {f}(x - 1) }} else {{ x }} }}\n")
}

/// Two crates, two examples, a library and its binary are modules of their
/// own: a bare call means the function of its own crate, however its
/// modules are named elsewhere.
#[test]
fn each_crate_root_has_its_own_modules() {
    let safe = "pub fn helper(x: u8) -> u8 { x }\n";
    let in_b = format!("{safe}{}", caller("taken", "helper(x)"));
    let examples = [
        ("examples/a.rs", violating("helper") + "fn main() {}\n"),
        ("examples/b.rs", format!("{in_b}fn main() {{}}\n")),
    ];
    let crates = [
        ("crates/a/src/lib.rs", "pub mod util;\n".to_string()),
        ("crates/a/src/util.rs", violating("helper")),
        ("crates/b/src/lib.rs", "pub mod util;\n".to_string()),
        ("crates/b/src/util.rs", in_b.clone()),
    ];
    let package = [
        ("src/lib.rs", violating("helper")),
        ("src/main.rs", format!("{in_b}fn main() {{}}\n")),
    ];
    let binary = [
        ("src/lib.rs", violating("helper")),
        (
            "src/bin/tool/main.rs",
            format!("mod cli;\n{safe}fn main() {{}}\n"),
        ),
        ("src/bin/tool/cli.rs", caller("taken", "crate::helper(x)")),
    ];
    for files in [&examples[..], &crates[..], &package[..], &binary[..]] {
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, c)| (*p, c.as_str())).collect();
        let found = violations_in(&refs);
        assert!(!found.contains(&"taken".to_string()), "{refs:?}: {found:?}");
    }
}

/// A call through a re-export or a `#[path]` module still reaches what it
/// names: a violating `work` keeps its caller a violation.
#[test]
fn a_path_through_a_re_export_or_a_path_module_still_reaches_its_target() {
    let lib = format!(
        "pub mod inner {{ {} }}\npub mod facade {{ pub use crate::inner::work; }}\n\
         pub mod glob {{ pub use crate::inner::*; }}\n#[path = \"imp_unix.rs\"] mod imp;\n{}{}{}",
        violating("work"),
        caller("through_facade", "facade::work(x)"),
        caller("through_glob", "crate::glob::work(x)"),
        caller("through_path", "imp::run(x)"),
    );
    let files = [
        ("src/lib.rs", lib.as_str()),
        ("src/imp_unix.rs", &violating("run")),
    ];
    let expected = [
        "inner::work",
        "run",
        "through_facade",
        "through_glob",
        "through_path",
    ];
    assert_eq!(violations_in(&files), expected);
}

/// A function an `extern` block declares at module level, or a module
/// re-exports from `std`, is no analysed function: a call of it is excused
/// beside a violating namesake.
#[test]
fn a_module_level_extern_function_calls_nothing_judged() {
    let lib = format!(
        "pub mod other {{ {} }}\nextern \"C\" {{ fn abs(x: u8) -> u8; }}\npub mod ffi;\n\
         pub mod compat {{ pub use std::cmp::max; }}\n{}{}{}",
        violating("abs"),
        caller("bare", "unsafe { abs(x) }"),
        caller("through_ffi", "unsafe { ffi::abs(x) }"),
        caller("through_compat", "compat::max(x, 1)"),
    );
    let ffi = "extern \"C\" { pub fn abs(x: u8) -> u8; }\n";
    let other = format!("pub mod other2 {{ {} }}\n", violating("max"));
    let files = [
        ("src/lib.rs", lib.as_str()),
        ("src/ffi.rs", ffi),
        ("src/m.rs", &other),
    ];
    let found = violations_in(&files);
    assert_eq!(found, ["other2::max", "other::abs"]);
}

/// A module that re-exports a function says nothing of where it stands: the
/// re-exported safe `imp::parse` excuses `format::parse`, a violating
/// `format::v1::parse` or another crate's `util::parse` does not stand in
/// its way.
#[test]
fn a_re_exported_safe_function_excuses_its_call() {
    let lib = format!(
        "mod imp {{ pub fn parse(x: u8) -> u8 {{ x }} }}\n\
         pub mod format {{ pub use crate::imp::parse;\npub mod v1 {{ {} }} }}\n{}",
        violating("parse"),
        caller("run", "format::parse(x)"),
    );
    let crate_a = format!(
        "pub mod util;\nmod imp {{ pub fn parse(x: u8) -> u8 {{ x }} }}\n{}",
        caller("run", "util::parse(x)")
    );
    let one = [("src/lib.rs", lib)];
    let two = [
        ("crates/a/src/lib.rs", crate_a),
        (
            "crates/a/src/util.rs",
            "pub use crate::imp::parse;\n".to_string(),
        ),
        ("crates/b/src/lib.rs", "pub mod util;\n".to_string()),
        ("crates/b/src/util.rs", violating("parse")),
    ];
    for files in [&one[..], &two[..]] {
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, c)| (*p, c.as_str())).collect();
        let found = violations_in(&refs);
        assert!(!found.contains(&"run".to_string()), "{found:?}");
    }
}

/// A re-export whose source the module tree cannot place (a sister crate, a
/// module behind `cfg_attr(path)` or in a macro) is no foreign function: a
/// violating `work` keeps its caller a violation.
#[test]
fn an_unplaced_re_export_is_not_foreign() {
    let lib = format!(
        "#[cfg_attr(unix, path = \"unix.rs\")]\nmod imp;\npub use imp::work;\n{}",
        caller("taken", "work(x)")
    );
    let files = [
        ("src/lib.rs", lib.as_str()),
        ("src/unix.rs", &violating("work")),
    ];
    assert!(violations_in(&files).contains(&"taken".to_string()));
    let a = format!("pub use b::work;\n{}", caller("taken", "crate::work(x)"));
    let files = [
        ("crates/a/src/lib.rs", a.as_str()),
        ("crates/b/src/lib.rs", &violating("work")),
    ];
    assert!(violations_in(&files).contains(&"taken".to_string()));
}

/// A module a `use` brings in names its own function: `clip::render` in
/// `group.rs` after `use crate::clip;` is `clip.rs`'s violating `render`,
/// whatever safe `render` stands elsewhere; so is one nested deeper
/// (`use crate::shapes::clip;`).
#[test]
fn an_imported_module_names_its_own_function() {
    let lib = "pub mod clip;\npub mod group;\npub mod path;\npub mod shapes;\n";
    let group = format!(
        "use crate::clip;\nuse crate::shapes::inner;\n{}{}",
        caller("taken", "clip::render(x)"),
        caller("deep", "inner::render(x)")
    );
    let files = [
        ("src/lib.rs", lib),
        ("src/clip.rs", &violating("render")),
        ("src/path.rs", "pub fn render(x: u8) -> u8 { x }\n"),
        (
            "src/shapes.rs",
            &format!("pub mod inner {{ {} }}\n", violating("render")),
        ),
        ("src/group.rs", &group),
    ];
    let found = violations_in(&files);
    assert_eq!(found, ["deep", "inner::render", "render", "taken"]);
}

/// A file the module tree does not reach (declared inside `cfg_if!`) still
/// finds the module a `use` brings in: `generic::decode` is `generic.rs`'s.
#[test]
fn an_unplaced_file_finds_an_imported_module() {
    let arch = "pub mod generic;\nmacro_rules! hidden { ($($i:item)*) => { $($i)* } }\nhidden! { pub mod x86; }\n";
    let x86 = format!(
        "use super::generic;\n{}",
        caller("taken", "generic::decode(x)")
    );
    let files = [
        (
            "src/lib.rs",
            "pub mod arch;\npub mod wasm { pub fn decode(x: u8) -> u8 { x } }\n",
        ),
        ("src/arch/mod.rs", arch),
        ("src/arch/generic.rs", &violating("decode")),
        ("src/arch/x86.rs", &x86),
    ];
    assert!(violations_in(&files).contains(&"taken".to_string()));
}

/// A method call says nothing of its receiver's type: `self.state.load()` on
/// an `AtomicUsize` is matched by name to the workspace's violating
/// `Config::load`, so `Cache::current` stays a violation although it calls
/// only `core`. Only a resolver can tell (#95, the SCIP index).
#[test]
fn a_method_call_on_a_foreign_receiver_is_matched_by_name_known_limit() {
    let code = "use std::sync::atomic::{AtomicUsize, Ordering};\n\
                pub struct Cache { state: AtomicUsize }\n\
                impl Cache { pub fn current(&self, x: u8) -> usize { if x > 3 { 0 } else { self.state.load(Ordering::SeqCst) } } }\n\
                pub struct Config;\n\
                impl Config { pub fn load(&self, n: u8) -> u8 { if n > 1 { self.load(n - 1) } else { n } } }\n";
    let found = violations_in(&[("src/lib.rs", code)]);
    assert_eq!(found, ["Cache::current", "Config::load"]);
}

/// Two roots that mount each other in builds that exclude each other: no
/// build has a module cycle, the walk over all builds must still end.
#[test]
fn roots_mounting_each_other_in_different_builds_end_the_walk() {
    let files = [
        (
            "src/lib.rs",
            "#[cfg_attr(test, path = \"main.rs\")]\nmod a;",
        ),
        (
            "src/main.rs",
            "#[cfg(not(test))]\n#[path = \"lib.rs\"]\nmod back;\nfn main() {}",
        ),
        ("src/a.rs", "fn unused() {}"),
    ];
    let found = super::helper_paths::analysed(&files, &[]);
    assert_eq!(
        super::test_macro_uses::dead_in(&found),
        ["dead code: unused — never called; consider removing"]
    );
}
