//! A run over a directory whose files cargo places by a package outside it
//! cannot name that package's targets; a directory of members can.

use super::cargo_metadata::{targets, workspace, write};
use crate::adapters::source::cargo_metadata::read;

/// Files of a layout: path and text.
type Layout = &'static [(&'static str, &'static str)];

/// Directories whose files cargo places by a package outside them: the
/// layout, the directory refused, and one analysed as it is.
const PLACED_FROM_OUTSIDE: &[(Layout, &str, &str)] = &[
    // Inside a package that holds no package of its own.
    (
        &[
            ("Cargo.toml", "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("src/lib.rs", "mod child;"),
            ("src/child.rs", ""),
        ],
        "src",
        "",
    ),
    // A folder of modules inside it, which holds no target.
    (
        &[
            ("Cargo.toml", "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("src/lib.rs", "mod child;"),
            ("src/child/mod.rs", "mod leaf;"),
            ("src/child/leaf.rs", ""),
        ],
        "src/child",
        "",
    ),
    // A member beside a target of the root package (`[lib] path`), whose
    // modules and lint level go by the folder above.
    (
        &[
            ("Cargo.toml", "[package]\nname = \"top\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"extra/other.rs\"\n\n[workspace]\nmembers = [\"extra/other\"]\n"),
            ("extra/other.rs", "mod child;"),
            ("extra/child.rs", ""),
            ("extra/other/Cargo.toml", "[package]\nname = \"other\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("extra/other/src/lib.rs", ""),
        ],
        "extra",
        "extra/other",
    ),
];

#[test]
fn a_directory_cargo_places_from_outside_is_not_placed_by_guess() {
    for (files, refused, analysed) in PLACED_FROM_OUTSIDE {
        let dir = workspace();
        write(dir.path(), files);
        let error = read(&dir.path().join(refused), None).expect_err("refused");
        assert!(
            error.contains("analyse the package folder"),
            "{refused}: {error}"
        );
        assert!(read(&dir.path().join(analysed), None).is_ok(), "{analysed}");
    }
}

#[test]
fn a_directory_of_members_keeps_what_cargo_says() {
    let dir = workspace();
    write(
        dir.path(),
        &[
            ("Cargo.toml", "[package]\nname = \"top\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\nmembers = [\"crates/a\"]\n"),
            ("src/lib.rs", ""),
            ("crates/a/Cargo.toml", "[package]\nname = \"a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("crates/a/src/lib.rs", ""),
        ],
    );
    let read = read(&dir.path().join("crates"), None).expect("cargo answers");
    let found = targets(&read);
    assert!(
        found.iter().any(|(_, _, root)| root == "a/src/lib.rs"),
        "{found:?}"
    );
}

#[test]
fn a_run_over_a_directory_knows_where_manifests_stand() {
    // Where the path rules may guess a package cargo does not list: a
    // nested project with a manifest, not a folder of a test target.
    let dir = workspace();
    let package = "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    write(
        dir.path(),
        &[
            ("Cargo.toml", package),
            ("src/lib.rs", ""),
            ("vendored/x/Cargo.toml", ""),
            ("checks/src/main.rs", "fn main() {}"),
            ("target/debug/Cargo.toml", ""),
            (".hidden/Cargo.toml", ""),
        ],
    );
    let found = read(dir.path(), None).expect("cargo answers");
    let dirs = found.manifest_dirs.expect("a directory run");
    let mut dirs: Vec<String> = dirs.into_iter().collect();
    dirs.sort();
    assert_eq!(dirs, ["", "vendored/x"]);
    // A manifest that is a link counts, as cargo reads it through the link.
    #[cfg(unix)]
    {
        write(dir.path(), &[("shared/Cargo.toml", "")]);
        std::fs::create_dir_all(dir.path().join("nested")).unwrap();
        let at = dir.path().join("nested/Cargo.toml");
        std::os::unix::fs::symlink("../shared/Cargo.toml", at).unwrap();
        let found = read(dir.path(), None).expect("cargo answers");
        let dirs = found.manifest_dirs.expect("a directory run");
        assert!(dirs.contains("nested"), "{dirs:?}");
    }
    let one = read(&dir.path().join("src/lib.rs"), None).expect("cargo answers");
    assert_eq!(
        one.manifest_dirs, None,
        "a run over one file guesses nothing"
    );
}

#[test]
fn a_module_mounted_beside_a_member_loses_its_package_s_lints_known_limit() {
    // The root package mounts `extra/other.rs` by `#[path]`; `extra/member`
    // is a member. A run over `extra` is the member's, and the module is
    // judged without the root package's lint level: which file a package
    // mounts is known only from its own files. Refusing such a directory
    // refused a folder of members beside a `trybuild` input, whose fallback
    // to the path rules lost every `[[test]] path` of the members.
    for lints in ["", "[lints.rust]\ndead_code = \"allow\"\n"] {
        let dir = workspace();
        let root = format!(
            "[package]\nname = \"top\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{lints}[workspace]\nmembers = [\"extra/member\"]\n"
        );
        let mut files = vec![("Cargo.toml", root.as_str())];
        files.extend(MOUNTED_BESIDE_A_MEMBER);
        write(dir.path(), &files);
        let found = read(&dir.path().join("extra"), None).expect("the member's");
        // No package of the module's and no lint level: the same either way.
        assert!(found
            .packages
            .iter()
            .all(|p| p.dir.as_deref() == Some("member") && p.dead_code.is_none()));
    }
}

/// The files beside the root manifest of the limit above.
const MOUNTED_BESIDE_A_MEMBER: Layout = &[
    ("src/lib.rs", "#[path = \"../extra/other.rs\"]\nmod child;"),
    ("extra/other.rs", ""),
    (
        "extra/member/Cargo.toml",
        "[package]\nname = \"member\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    ),
    ("extra/member/src/lib.rs", ""),
    ("extra/ui/bad_type.rs", ""),
];
