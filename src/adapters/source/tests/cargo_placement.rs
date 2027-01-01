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
