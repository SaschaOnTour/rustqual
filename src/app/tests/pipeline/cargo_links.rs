//! A target and a package folder reached through a link are read where the
//! walk reads them: a folder where the link leads, a file by the name cargo
//! gives it, its modules beside that name.

use super::cargo_declared::{dead_with_cargo, folder, manifest, missed, ALLOW, CHECKS, LIB};
use crate::adapters::source::cargo_metadata::read;
use crate::domain::findings::DryFindingKind;

#[cfg(unix)]
#[test]
fn a_target_file_that_links_elsewhere_finds_its_modules_beside_the_link() {
    // `tests/smoke.rs` links to `ui/real.rs`, which mounts `cases`: rustc
    // reads `tests/cases.rs`, the one beside the link; `tests/ui/cases.rs` is
    // a file no target builds, and `real.rs` under its own name is none.
    let member = manifest(
        "p",
        "autotests = false\n[[test]]\nname = \"smoke\"\npath = \"tests/smoke.rs\"\n",
    );
    let real = "mod cases;\n#[test] fn ok() { cases::fill(); }";
    let cases = "pub fn fill() { let _ = 1 + 1; }";
    let phantom = "fn phantom() {}\npub fn fill() {}";
    let (_dir, here) = folder(&[
        ("Cargo.toml", &member),
        ("src/lib.rs", LIB),
        ("tests/ui/real.rs", real),
        ("tests/cases.rs", cases),
        ("tests/ui/cases.rs", phantom),
    ]);
    std::os::unix::fs::symlink("ui/real.rs", here.join("tests/smoke.rs")).unwrap();
    let files = [
        ("src/lib.rs", LIB),
        ("tests/smoke.rs", real),
        ("tests/ui/real.rs", real),
        ("tests/cases.rs", cases),
        ("tests/ui/cases.rs", phantom),
    ];
    assert_eq!(dead_with_cargo(&here, None, &files), vec![]);
}

/// A root package `top` around a member folder `sub` that links to
/// `physical`; the member has `autotests = false` and builds `src/lib.rs`
/// as a test, with `more` in its manifest; the folder.
#[cfg(unix)]
fn with_a_linked_member(
    more: &str,
    files: &[(&str, &str)],
) -> (tempfile::TempDir, std::path::PathBuf) {
    let root = manifest("top", "[workspace]\nmembers = [\"sub\"]\n");
    let member = manifest(
        "sub",
        &format!("autolib = false\nautotests = false\n{more}[[test]]\nname = \"smoke\"\npath = \"src/lib.rs\"\n"),
    );
    let mut all = vec![("Cargo.toml", root.as_str()), ("src/lib.rs", LIB)];
    all.push(("physical/Cargo.toml", &member));
    all.extend_from_slice(files);
    let (dir, here) = folder(&all);
    std::os::unix::fs::symlink("physical", here.join("sub")).unwrap();
    (dir, here)
}

#[cfg(unix)]
#[test]
fn the_files_of_a_linked_member_are_placed_by_its_folder() {
    // `tests/disabled.rs` is built by no target of the member, in a run over
    // the workspace (which reads the folder as `physical`) and over `sub`.
    let disabled = "fn disabled() {}";
    let (_dir, here) = with_a_linked_member(
        "",
        &[
            ("physical/src/lib.rs", CHECKS),
            ("physical/tests/disabled.rs", disabled),
        ],
    );
    let files = [
        ("src/lib.rs", LIB),
        ("physical/src/lib.rs", CHECKS),
        ("physical/tests/disabled.rs", disabled),
    ];
    assert_eq!(dead_with_cargo(&here, None, &files), missed());
    let files = [("src/lib.rs", CHECKS), ("tests/disabled.rs", disabled)];
    assert_eq!(dead_with_cargo(&here.join("sub"), None, &files), missed());
}

#[cfg(unix)]
#[test]
fn a_run_over_a_module_of_a_linked_member_takes_the_member_s_lint_level() {
    let checks = format!("mod extra;\n{CHECKS}");
    let extra = "fn extra() {}";
    let (_dir, here) = with_a_linked_member(
        ALLOW,
        &[
            ("physical/src/lib.rs", &checks),
            ("physical/src/extra.rs", extra),
        ],
    );
    let file = here.join("sub/src/extra.rs");
    assert_eq!(
        dead_with_cargo(&file, Some("t.rs"), &[("t.rs", extra)]),
        vec![]
    );
}

#[cfg(unix)]
#[test]
fn a_target_file_linking_out_of_the_analysed_folder_is_still_a_target_reaching_in() {
    // The package around declares `sub/src/lib.rs` as its test; the file
    // links out of `sub`, but the walk reads it in `sub`, where the
    // package's modules and lint level are not known: the run is refused.
    let root = manifest(
        "top",
        "[workspace]\nmembers = [\"sub\"]\n[[test]]\nname = \"smoke\"\npath = \"sub/src/lib.rs\"\n",
    );
    let member = manifest("s", "autolib = false\n");
    let (_dir, here) = folder(&[
        ("Cargo.toml", &root),
        ("src/lib.rs", LIB),
        ("outside.rs", CHECKS),
        ("sub/Cargo.toml", &member),
        ("sub/src/main.rs", "fn main() {}"),
    ]);
    std::os::unix::fs::symlink("../../outside.rs", here.join("sub/src/lib.rs")).unwrap();
    assert!(read(&here.join("sub"), None).is_err());
}

#[cfg(unix)]
#[test]
fn a_run_over_a_module_takes_the_level_of_the_deepest_folder_holding_it_where_links_lead() {
    // The member `parent` is listed through a long link, `child` lies in
    // its folder and allows dead code: the file is `child`'s, whatever the
    // link's length.
    let root =
        "[workspace]\nmembers = [\"parents/links/current/owner\", \"packages/parent/child\"]\n";
    let child = manifest("child", ALLOW);
    let extra = "fn extra() {}";
    let (_dir, here) = folder(&[
        ("Cargo.toml", root),
        ("packages/parent/Cargo.toml", &manifest("parent", "")),
        ("packages/parent/src/lib.rs", LIB),
        ("packages/parent/child/Cargo.toml", &child),
        ("packages/parent/child/src/lib.rs", "mod extra;"),
        ("packages/parent/child/src/extra.rs", extra),
    ]);
    std::fs::create_dir_all(here.join("parents/links/current")).unwrap();
    let link = here.join("parents/links/current/owner");
    std::os::unix::fs::symlink("../../../packages/parent", link).unwrap();
    let file = here.join("packages/parent/child/src/extra.rs");
    assert_eq!(
        dead_with_cargo(&file, Some("t.rs"), &[("t.rs", extra)]),
        vec![]
    );
}

#[cfg(unix)]
#[test]
fn a_module_in_a_linked_folder_is_judged_where_the_link_leads_known_limit() {
    // `tests/link` links to `src`, and the test mounts `link/cases.rs`: the
    // walk does not enter a linked folder, so the module is read as
    // `src/cases.rs`, a file nothing mounts there, and what only the test
    // calls is reported test-only.
    let member = manifest(
        "p",
        "autotests = false\n[[test]]\nname = \"smoke\"\npath = \"tests/smoke.rs\"\n",
    );
    let smoke = "#[path = \"link/cases.rs\"] mod cases;\n#[test] fn ok() { cases::fill(); }";
    let cases = "fn unused() {}\npub fn fill() { let _ = 1 + 1; }";
    let (_dir, here) = folder(&[
        ("Cargo.toml", &member),
        ("src/lib.rs", LIB),
        ("src/cases.rs", cases),
        ("tests/smoke.rs", smoke),
    ]);
    std::os::unix::fs::symlink("../src", here.join("tests/link")).unwrap();
    let files = [
        ("src/lib.rs", LIB),
        ("src/cases.rs", cases),
        ("tests/smoke.rs", smoke),
    ];
    let found = dead_with_cargo(&here, None, &files);
    let expected = vec![
        ("fill".to_string(), DryFindingKind::DeadCodeTestOnly),
        ("unused".to_string(), DryFindingKind::DeadCodeUncalled),
    ];
    assert_eq!(found, expected);
}
