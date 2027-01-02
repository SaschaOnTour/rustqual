//! A target `cargo metadata` lists is the target it is, with the lint level
//! of the package declaring it, whatever folder holds its file: a nested
//! project, a sibling package declaring it, a linked folder, a second link.

use std::path::Path;

use crate::adapters::source::cargo_metadata::read;
use crate::domain::findings::DryFindingKind;

/// A manifest of a package `name`, with `more` after its `[package]` table.
pub(super) fn manifest(name: &str, more: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{more}")
}

pub(super) const LIB: &str = "pub fn compute() {}\n// qual:api\npub fn work() { compute() }";

/// A test target's file: a helper it runs and a function nothing calls.
pub(super) const CHECKS: &str =
    "fn missed() {}\nfn helper() { let _ = 1 + 1; }\n#[test] fn ok() { helper(); }";

/// A fresh folder with `files`, canonical.
pub(super) fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let here = std::fs::canonicalize(dir.path()).unwrap();
    for (path, text) in files {
        let path = here.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    (dir, here)
}

/// The dead-code findings of the analysed `files`, as (name, kind), with
/// what cargo answers for `root` (a file: named `display`).
pub(super) fn dead_with_cargo(
    root: &Path,
    display: Option<&str>,
    files: &[(&str, &str)],
) -> Vec<(String, DryFindingKind)> {
    super::cargo_targets::dead(files, Some(read(root, display).expect("cargo answers")))
}

pub(super) fn missed() -> Vec<(String, DryFindingKind)> {
    vec![("missed".to_string(), DryFindingKind::DeadCodeUncalled)]
}

pub(super) const ALLOW: &str = "[lints.rust]\ndead_code = \"allow\"\n";

const SMOKE: &str = "[[test]]\nname = \"smoke\"\npath = \"checks/src/lib.rs\"\n";

#[test]
fn a_declared_test_in_a_nested_project_is_the_declaring_package_s() {
    // `checks` has a manifest of its own and builds only its `main.rs`; the
    // root package builds `checks/src/lib.rs` as its test `smoke`.
    let checks = manifest("checks", "autolib = false\n[workspace]\n");
    for (lints, expected) in [("", missed()), (ALLOW, vec![])] {
        let root = manifest("p", &format!("{lints}{SMOKE}"));
        let (_dir, here) = folder(&[
            ("Cargo.toml", &root),
            ("src/lib.rs", LIB),
            ("checks/Cargo.toml", &checks),
            ("checks/src/main.rs", "fn main() {}"),
            ("checks/src/lib.rs", CHECKS),
        ]);
        let files = [
            ("src/lib.rs", LIB),
            ("checks/src/main.rs", "fn main() {}"),
            ("checks/src/lib.rs", CHECKS),
        ];
        assert_eq!(dead_with_cargo(&here, None, &files), expected, "{lints}");
    }
}

#[test]
fn a_declared_test_takes_the_lint_level_of_the_package_declaring_it() {
    // Both packages are members; the root declares `checks/src/lib.rs`, the
    // folder's own package does not build it. The root's level counts, not
    // the nearest folder's.
    let members = "[workspace]\nmembers = [\"checks\"]\n";
    for (owner, folder_s, expected) in [(ALLOW, "", vec![]), ("", ALLOW, missed())] {
        let root = manifest("p", &format!("{owner}{SMOKE}{members}"));
        let checks = manifest("checks", &format!("autolib = false\n{folder_s}"));
        let (_dir, here) = folder(&[
            ("Cargo.toml", &root),
            ("src/lib.rs", LIB),
            ("checks/Cargo.toml", &checks),
            ("checks/src/main.rs", "fn main() {}"),
            ("checks/src/lib.rs", CHECKS),
        ]);
        let files = [
            ("src/lib.rs", LIB),
            ("checks/src/main.rs", "fn main() {}"),
            ("checks/src/lib.rs", CHECKS),
        ];
        let found = dead_with_cargo(&here, None, &files);
        assert_eq!(found, expected, "owner {owner:?}");
        // A run over the file alone says the same.
        let file = here.join("checks/src/lib.rs");
        let alone = dead_with_cargo(&file, Some("t.rs"), &[("t.rs", CHECKS)]);
        assert_eq!(alone, expected, "owner {owner:?}, alone");
    }
}

#[test]
fn a_test_a_sibling_package_declares_is_its_in_a_run_over_the_file() {
    let provider = |lints: &str| {
        manifest(
            "provider",
            &format!("{lints}[[test]]\nname = \"smoke\"\npath = \"../checks/src/lib.rs\"\n"),
        )
    };
    let checks = manifest("checks", "autolib = false\n");
    for (lints, expected) in [("", missed()), (ALLOW, vec![])] {
        let provider = provider(lints);
        let (_dir, here) = folder(&[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"provider\", \"checks\"]\n",
            ),
            ("provider/Cargo.toml", &provider),
            ("provider/src/lib.rs", ""),
            ("checks/Cargo.toml", &checks),
            ("checks/src/main.rs", "fn main() {}"),
            ("checks/src/lib.rs", CHECKS),
        ]);
        let file = here.join("checks/src/lib.rs");
        let alone = dead_with_cargo(&file, Some("t.rs"), &[("t.rs", CHECKS)]);
        assert_eq!(alone, expected, "{lints}");
    }
}

#[cfg(unix)]
#[test]
fn a_test_in_a_linked_folder_outside_its_package_is_its_in_a_run_over_it() {
    // `pkg/alias` links to `outside`, a folder beside the package.
    for (lints, expected) in [("", missed()), (ALLOW, vec![])] {
        let root = manifest(
            "p",
            &format!("{lints}[[test]]\nname = \"smoke\"\npath = \"alias/lib.rs\"\n"),
        );
        let (_dir, here) = folder(&[
            ("pkg/Cargo.toml", &root),
            ("pkg/src/lib.rs", LIB),
            ("outside/lib.rs", CHECKS),
        ]);
        std::os::unix::fs::symlink("../outside", here.join("pkg/alias")).unwrap();
        let file = here.join("pkg/alias/lib.rs");
        let alone = dead_with_cargo(&file, Some("t.rs"), &[("t.rs", CHECKS)]);
        assert_eq!(alone, expected, "{lints}");
    }
}

#[cfg(unix)]
#[test]
fn the_file_a_test_links_to_and_a_second_link_are_production_code_known_limit() {
    // `tests/smoke.rs` links to `src/fixture.rs`, and so does `src/linked.rs`:
    // the analysis reads all three; neither the file the link leads to nor
    // the second link is the target (as a target, a name starts a module tree
    // from its own folder, which pulled in a file cargo never builds), so
    // `helper` is reported there as test-only.
    let (_dir, here) = folder(&[
        ("Cargo.toml", &manifest("p", "")),
        ("src/lib.rs", LIB),
        ("src/fixture.rs", CHECKS),
    ]);
    for link in ["tests/smoke.rs", "src/linked.rs"] {
        let at = here.join(link);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(here.join("src/fixture.rs"), at).unwrap();
    }
    let files = [
        ("src/lib.rs", LIB),
        ("src/fixture.rs", CHECKS),
        ("src/linked.rs", CHECKS),
        ("tests/smoke.rs", CHECKS),
    ];
    let found = dead_with_cargo(&here, None, &files);
    let uncalled = ("missed".to_string(), DryFindingKind::DeadCodeUncalled);
    let test_only = ("helper".to_string(), DryFindingKind::DeadCodeTestOnly);
    let mut expected = vec![test_only; 2];
    expected.extend(vec![uncalled; 3]);
    assert_eq!(found, expected);
}

#[test]
fn a_nested_project_s_library_a_test_also_builds_is_judged_as_the_test_known_limit() {
    // `checks`, a project cargo does not list, builds `src/lib.rs` as its
    // library; the root builds it as its test `smoke`. What the nested
    // project builds is not in the metadata (with `autolib = false` it builds
    // no library there, see above), so the file is the test alone, where
    // `qual:api` excuses nothing: `api` is reported.
    let checks = manifest("checks", "[workspace]\n");
    let root = manifest("p", SMOKE);
    let text = format!("{CHECKS}\n// qual:api\npub fn api() {{}}");
    let (_dir, here) = folder(&[
        ("Cargo.toml", &root),
        ("src/lib.rs", LIB),
        ("checks/Cargo.toml", &checks),
        ("checks/src/lib.rs", &text),
    ]);
    let files = [("src/lib.rs", LIB), ("checks/src/lib.rs", text.as_str())];
    let api = ("api".to_string(), DryFindingKind::DeadCodeUncalled);
    let mut expected = vec![api];
    expected.extend(missed());
    assert_eq!(dead_with_cargo(&here, None, &files), expected);
}

#[test]
fn a_root_two_packages_declare_at_different_levels_takes_the_more_permissive() {
    // `first` builds its library with `dead_code` allowed, `second` builds
    // the same file as a test at the default level. Which build each level
    // holds for is not kept: the more permissive one counts, so nothing is
    // reported (`intonly` and `unused`, which the test build warns about,
    // are missed; reporting by the stricter level reported `prodonly`, which
    // only the library has).
    let text = "#[cfg(not(test))] fn prodonly() {}\n#[cfg(test)] fn intonly() {}\nfn unused() {}";
    let first = manifest("first", ALLOW);
    let second = manifest(
        "second",
        "[[test]]\nname = \"smoke\"\npath = \"../first/src/lib.rs\"\n",
    );
    let (_dir, here) = folder(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"first\", \"second\"]\n",
        ),
        ("first/Cargo.toml", &first),
        ("first/src/lib.rs", text),
        ("second/Cargo.toml", &second),
        ("second/src/lib.rs", ""),
    ]);
    let files = [("first/src/lib.rs", text), ("second/src/lib.rs", "")];
    assert_eq!(dead_with_cargo(&here, None, &files), vec![]);
}

#[cfg(unix)]
#[test]
fn a_member_folder_that_is_a_link_is_the_member_s_in_a_run_over_it() {
    // `sub` links to `physical`; the member builds `src/lib.rs` as a test.
    // The workspace root is a package too, around the folder.
    let root = manifest("top", "[workspace]\nmembers = [\"sub\"]\n");
    let member = manifest(
        "sub",
        "autolib = false\n[[test]]\nname = \"smoke\"\npath = \"src/lib.rs\"\n",
    );
    let (_dir, here) = folder(&[
        ("Cargo.toml", &root),
        ("src/lib.rs", LIB),
        ("physical/Cargo.toml", &member),
        ("physical/src/lib.rs", CHECKS),
    ]);
    std::os::unix::fs::symlink("physical", here.join("sub")).unwrap();
    let files = [("src/lib.rs", CHECKS)];
    assert_eq!(dead_with_cargo(&here.join("sub"), None, &files), missed());
}
