//! Which files Cargo compiles as a crate root — the single source of truth.
//!
//! A crate root is what makes a directory a *package*: the default
//! `src/lib.rs` / `src/main.rs`, and Cargo's two autobinary forms
//! `src/bin/<name>.rs` and `src/bin/<name>/main.rs`. Anything deeper under
//! `src/bin/` is a module of one of those binaries, not a root of its own.
//!
//! Two passes need this and must not disagree: cfg-test classification asks
//! *which directories are package roots* (so `<root>/tests/**` is an
//! integration test), external reachability asks *where a module tree starts*
//! and whether it is a library (only a library exposes anything outside).
//!
//! Derived from the parsed `.rs` set alone — no manifest, no filesystem. The
//! documented gap is a custom `[lib] path = …` / `[[bin]] path = …` layout,
//! which no path rule can detect. Callers pass forward-slash normalised paths.

use std::collections::HashSet;

/// Cargo's target directories beside `src/`: each file directly in one, and
/// each `<name>/main.rs` there, is the root of a crate of its own, named after
/// the test, example or bench.
pub(crate) const TARGET_DIRS: [&str; 3] = ["tests", "examples", "benches"];

/// The two kinds of crate root. They are distinguished because only a library
/// exposes items to consumers outside the crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CrateRootKind {
    Lib,
    Bin,
}

/// If `path` is a crate root, the owning package directory (`""` for the
/// analysis-root crate) and which kind of root it is.
/// Integration: combines the library and binary lookups.
pub(crate) fn crate_root_of(path: &str) -> Option<(&str, CrateRootKind)> {
    owner_with_tail(path, "src/lib.rs")
        .map(|owner| (owner, CrateRootKind::Lib))
        .or_else(|| binary_root_owner(path).map(|owner| (owner, CrateRootKind::Bin)))
}

/// The owner of a binary root: the default `src/main.rs` or an autobinary.
/// Integration: two lookups, first match wins.
fn binary_root_owner(path: &str) -> Option<&str> {
    owner_with_tail(path, "src/main.rs").or_else(|| autobinary_owner(path))
}

/// Owner directory of an autobinary crate root under `src/bin/` (`""` for a
/// top-level one), or `None`.
/// Operation: prefix split + filter, own logic hidden in the closure.
fn autobinary_owner(path: &str) -> Option<&str> {
    path.strip_prefix("src/bin/")
        .map(|name| ("", name))
        .or_else(|| path.split_once("/src/bin/"))
        .filter(|(_, name)| is_autobinary_tail(name))
        .map(|(owner, _)| owner)
}

/// The part after `src/bin/` of Cargo's two autobinary forms: `<name>.rs` and
/// `<name>/main.rs`. `tools/helper.rs` is neither — it is a module of some
/// binary, and claiming it as a root would invent a package.
/// Operation: segment count + suffix tests, no own calls.
fn is_autobinary_tail(name: &str) -> bool {
    let depth = name.matches('/').count();
    (depth == 0 && name.ends_with(".rs")) || (depth == 1 && name.ends_with("/main.rs"))
}

/// Owner directory of a path ending in `<owner>/{tail}` (`""` when the path
/// equals `tail`), or `None`. Boundary-aware via the trailing `/`.
/// Operation: suffix matching, no own calls.
fn owner_with_tail<'a>(path: &'a str, tail: &str) -> Option<&'a str> {
    (path == tail)
        .then_some("")
        .or_else(|| path.strip_suffix(tail).and_then(|p| p.strip_suffix('/')))
}

/// The package directories among `paths`: those holding a crate root (`""`
/// for the analysis root).
/// Operation: filter_map over the paths, own call in the closure.
pub(crate) fn package_roots_among<'a>(paths: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let owner = |path: &'a str| crate_root_of(path).map(|(owner, _)| owner.to_string());
    paths.filter_map(owner).collect()
}

/// Which target directory of a package in `package_roots` the target `path`
/// is the root of: `tests/it.rs` and `tests/suite/main.rs` are test targets,
/// `tests/suite/part.rs` none. `None` for anything else.
/// Operation: owner scan + tail shape, no own calls.
pub(crate) fn target_dir_of(path: &str, package_roots: &HashSet<String>) -> Option<&'static str> {
    let segments: Vec<&str> = path.split('/').collect();
    let at = |index: usize| {
        let owner = segments[..index].join("/");
        let dir = TARGET_DIRS.iter().find(|dir| **dir == segments[index])?;
        let tail = &segments[index + 1..];
        let shape = match tail {
            [file] => file.ends_with(".rs"),
            [_, file] => *file == "main.rs",
            _ => false,
        };
        (shape && package_roots.contains(&owner)).then_some(*dir)
    };
    (0..segments.len()).find_map(at)
}

/// Whether Cargo compiles `path` as the root of a crate: a library, a binary,
/// or a test, example or bench target of a package in `package_roots`.
/// Integration: two lookups.
pub(crate) fn is_any_crate_root(path: &str, package_roots: &HashSet<String>) -> bool {
    crate_root_of(path).is_some() || target_dir_of(path, package_roots).is_some()
}
