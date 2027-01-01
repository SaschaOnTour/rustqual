//! Detection of `#[cfg(test)]`-reachable files across the parsed tree.
//!
//! This module identifies which source files are test-only — both those
//! declared directly with `#[cfg(test)] mod foo;` and their transitive
//! `mod` descendants. The dead-code and test-quality analyzers use the
//! resulting set to classify functions as test helpers rather than
//! production code.

use std::collections::HashSet;

use super::cfg_formula::{Formula, TEST};
/// Borrowed workspace slice shape. The test-file detector never needs
/// the source content (the middle `String` in the pipeline's parsed
/// tuple), just path + AST — so the internal helpers only take these.
/// Adapters (`collect_cfg_test_file_paths`) translate from their
/// richer tuple shape without cloning the ASTs.
pub(crate) use super::child_paths::{ChildPathResolver, ParsedRefs};
use super::crate_roots::CrateRoots;
use super::lint_levels::Levels;
pub(crate) use super::mount_conditions::MountConditions;
use super::mount_conditions::{starting, Arrival};

/// Compute the set of source paths that are compiled in test builds only:
/// what the test targets, `#[cfg(test)] mod`s and `cfg_attr(test, path =
/// …)` reach and no build without `test` does, files that say
/// `#![cfg(test)]`, and the files of a package's `tests/` nothing mounts.
/// Trivial: the borrowed form.
pub(crate) fn cfg_test_files(
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> HashSet<String> {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    cfg_test_files_from_refs(&refs, roots)
}

/// `cfg_test_files` under the path rules alone.
/// Trivial: delegation.
// qual:test_helper
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn collect_cfg_test_file_paths(
    parsed: &[(String, String, syn::File)],
) -> HashSet<String> {
    cfg_test_files(parsed, &CrateRoots::of_parsed(parsed, None))
}

/// Borrowed variant for callers that don't have owned `syn::File`
/// tuples on hand (e.g. the architecture analyzer running over
/// `AnalysisContext`). Semantics identical to the owned form — the
/// detector never reads the source content String, only path + AST.
/// Operation: one walk, then a filter, own calls in closures.
pub(crate) fn cfg_test_files_from_refs(
    parsed: &ParsedRefs<'_>,
    roots: &CrateRoots,
) -> HashSet<String> {
    let resolver = ChildPathResolver::from_parsed(parsed, roots);
    let conditions = mount_conditions(parsed, &resolver, roots);
    let is_test = |(path, file): &&(&str, &syn::File)| conditions.is_test_file(path, file);
    let tests = parsed.iter().filter(is_test);
    tests.map(|(path, _)| path.to_string()).collect()
}

/// Where each file is compiled: the module tree walked from the crate roots,
/// each in the builds of its target.
/// Operation: delegation with the starts.
pub(crate) fn mount_conditions(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
    roots: &CrateRoots,
) -> MountConditions {
    let starts = Starts::among(parsed, resolver, roots);
    MountConditions::walk(parsed, resolver, |path| starts.of(path))
}

/// The builds each crate root, and each file nothing mounts, starts in.
struct Starts<'r> {
    integration: HashSet<String>,
    fixtures: HashSet<String>,
    roots: &'r CrateRoots,
}

impl<'r> Starts<'r> {
    /// Operation: two sets, own calls.
    fn among(
        parsed: &ParsedRefs<'_>,
        resolver: &ChildPathResolver<'_>,
        roots: &'r CrateRoots,
    ) -> Self {
        Self {
            integration: integration_test_files(parsed, roots),
            fixtures: fixtures(parsed, resolver, roots),
            roots,
        }
    }

    /// A library, binary or example root in every build, unless it lies in
    /// a package's `tests/` or only another package mounts it (a fixture);
    /// any other root (a test target, a bench) with `test`. Where cargo
    /// lists the root, its kind alone decides, wherever it lies; a build
    /// script is built without `test` only. A file nothing mounts in every
    /// build, in a package's `tests/` with `test`.
    /// At the level the package's `[lints]` give, where metadata says.
    /// Operation: comparisons.
    fn of(&self, path: &str) -> Arrival {
        let test = Formula::atom(TEST);
        let root = self.roots.is_root(path);
        let built = match root {
            true => self.roots.is_build_root(path) && !self.fixtures.contains(path),
            false => true,
        };
        let present = match (root && self.roots.is_listed(path), built) {
            _ if self.roots.is_build_script(path) => test.not(),
            (true, true) => Formula::True,
            (true, false) => test,
            (false, true) if !self.integration.contains(path) => Formula::True,
            (false, _) => test,
        };
        let lint = self.roots.dead_code_lint(path).map(Levels::of_manifest);
        starting(present, &lint.unwrap_or(Levels::REPORT))
    }
}

/// The crate roots a file of another package mounts by a `mod` and no file
/// of their own (`testdata/pkg/src/lib.rs` under another package's tests):
/// the input of those tests, no target of its own. Where such a `mod` is
/// compiled without `test`, the walk finds that.
/// Operation: filter over the declarations, own calls in closures.
fn fixtures(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
    roots: &CrateRoots,
) -> HashSet<String> {
    let package_of = |path: &str| roots.package_of(path).map(str::to_string);
    let (mut foreign, mut own) = (HashSet::new(), HashSet::new());
    for (path, file) in parsed {
        for e in external_mods(&file.items) {
            let children = resolver.resolve(path, &e.enclosing, e.item).into_iter();
            for child in children.filter(|child| resolver.is_crate_root(child)) {
                match package_of(&child) == package_of(path) {
                    true => own.insert(child),
                    false => foreign.insert(child),
                };
            }
        }
    }
    // A root of a package cargo lists is a target, no fixture.
    let fixture = |root: &&String| !roots.is_listed(root);
    foreign.difference(&own).filter(fixture).cloned().collect()
}

/// Yields the owner directory of **every** `tests/` directory component in
/// `path` (`""` when `tests` is the leading component). A path may contain
/// more than one — e.g. a package nested under a directory literally named
/// `tests` (`fixtures/tests/retry/tests/it.rs`) has owners `fixtures` and
/// `fixtures/tests/retry`; the caller checks each against the package roots,
/// so the package's own `tests/` is matched at the right root. Boundary-
/// aware: `mytests/x.rs` does not match.
/// Operation: segment scan + slicing, own logic hidden in the closure.
fn tests_dir_owners(path: &str) -> impl Iterator<Item = &str> + '_ {
    path.char_indices().filter_map(move |(i, _)| {
        let at_segment_start = i == 0 || path.as_bytes()[i - 1] == b'/';
        (at_segment_start && path[i..].starts_with("tests/")).then(|| {
            if i == 0 {
                ""
            } else {
                &path[..i - 1]
            }
        })
    })
}

/// True for source paths Cargo compiles as integration-test binaries:
/// a file inside a `tests/` directory at a **package root** — the
/// directory owning that `tests/` must itself be a package root (i.e. be
/// in `package_roots`, derived from crate-root files). This matches
/// `tests/foo.rs` (analysis-root crate) and `crates/<name>/tests/foo.rs`,
/// but NOT a `tests/` directory without a sibling crate root
/// (`fixtures/tests/...`, `tools/shared/tests/...`, a coincidental
/// `src/`+`tests/` pair) nor one nested under a package's `src/`
/// (`src/foo/tests/bar.rs`, a unit-test submodule reached via
/// `#[cfg(test)] mod`).
///
/// This is the single source of truth for the integration-test path
/// rule; it feeds only the cfg-test file set, which every dimension then
/// consults — so the rule cannot drift. Callers pass forward-slash
/// normalised paths.
/// Operation: owner lookup + set membership, no own calls.
pub(crate) fn is_integration_test_path(path: &str, package_roots: &HashSet<String>) -> bool {
    tests_dir_owners(path).any(|owner| package_roots.contains(owner))
}

/// Files Cargo automatically treats as integration tests — everything
/// inside a package-root `tests/` directory. Each is its own test
/// binary; no production code lives there.
/// Operation: derive package roots, then filter, no logic.
fn integration_test_files(parsed: &ParsedRefs<'_>, roots: &CrateRoots) -> HashSet<String> {
    parsed
        .iter()
        .map(|(path, _)| *path)
        .filter(|p| is_integration_test_path(roots.in_package(p), roots.packages()))
        .map(String::from)
        .collect()
}

/// The files of a package's `tests/` directory that no test target mounts.
/// Cargo builds `tests/<name>.rs` and `tests/<name>/main.rs` as test targets,
/// together with the modules they declare; anything else there (the inputs
/// of trybuild or compiletest, each a program of its own, unused items often
/// the point of it) is no code of the package, unless another crate root
/// mounts it. Without metadata a test target declared with another `path`
/// in `Cargo.toml` is among them, which only withholds findings.
/// Operation: the targets, their modules, the rest, own calls in closures.
pub(crate) fn unmounted_test_files(parsed: &ParsedRefs<'_>, roots: &CrateRoots) -> HashSet<String> {
    let resolver = ChildPathResolver::from_parsed(parsed, roots);
    let all = integration_test_files(parsed, roots);
    // A root cargo lists there is a target whatever its kind (`[[bin]] path
    // = "tests/tools/app.rs"`).
    let is_target =
        |path: &&String| roots.is_test_target(path) || roots.is_listed(path) && roots.is_root(path);
    let mut mounted: HashSet<String> = all.iter().filter(is_target).cloned().collect();
    // What a crate root outside `tests/` mounts (`#[path = "../tests/x.rs"]
    // mod x;` in a library's unit tests) is compiled too; a package inside
    // `tests/` is a fixture, its roots no targets.
    let outside = resolver.crate_roots().filter(|root| !all.contains(*root));
    mounted.extend(outside.map(str::to_string));
    propagate_cfg_test_through_plain_mods(parsed, &resolver, &mut mounted);
    all.difference(&mounted).cloned().collect()
}

/// One out-of-line `mod name;` a file declares, with what locating it needs:
/// the inline `mod {}` chain enclosing it.
///
/// Shared rather than private because two things propagate down the same
/// module tree: test context, and the `dead_code` lint level (`dry`'s
/// `inherited_allow`). One walk, so the two cannot disagree about which file a
/// `mod` names.
pub(crate) struct ExternalMod<'a> {
    /// The inline `mod {}` blocks around the declaration, outermost first:
    /// their attributes (a lint level) cover it too.
    pub(crate) enclosing: Vec<&'a syn::ItemMod>,
    pub(crate) item: &'a syn::ItemMod,
}

/// Every out-of-line `mod name;` in a file, descending through inline
/// `mod {}` blocks. A declaration nested in one is a real declaration: it just
/// needs the enclosing chain to locate its file, since a module's children live
/// in *its* directory, not the file's.
/// Trivial: the walk from the file's top.
pub(crate) fn external_mods(items: &[syn::Item]) -> Vec<ExternalMod<'_>> {
    mods_within(items, &[])
}

/// Integration: per-item delegation.
// qual:recursive
fn mods_within<'a>(items: &'a [syn::Item], enclosing: &[&'a syn::ItemMod]) -> Vec<ExternalMod<'a>> {
    items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Mod(m) => Some(m),
            _ => None,
        })
        .flat_map(|m| mod_declarations(m, enclosing))
        .collect()
}

/// One `mod` item: an out-of-line declaration is itself the result; an inline
/// block contributes what its body declares, one level deeper.
/// Operation: selects between the two shapes, own calls hidden in the closures.
// qual:recursive
fn mod_declarations<'a>(
    m: &'a syn::ItemMod,
    enclosing: &[&'a syn::ItemMod],
) -> Vec<ExternalMod<'a>> {
    let declaration = || {
        vec![ExternalMod {
            enclosing: enclosing.to_vec(),
            item: m,
        }]
    };
    let descend = |inner: &'a [syn::Item]| {
        let enclosing = [enclosing, &[m]].concat();
        mods_within(inner, &enclosing)
    };
    m.content
        .as_ref()
        .map_or_else(declaration, |(_, inner)| descend(inner))
}

/// Propagate a set of files through plain `mod foo;` chains until fix-point:
/// a sub-module declared inside a file of the set joins it. Spreads cfg-test
/// status, and what a test target mounts.
fn propagate_cfg_test_through_plain_mods(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
    set: &mut HashSet<String>,
) {
    let path_to_file: std::collections::HashMap<&str, &syn::File> =
        parsed.iter().map(|(p, f)| (*p, *f)).collect();
    loop {
        let new_children: Vec<String> = set
            .iter()
            .filter_map(|parent_path| {
                path_to_file
                    .get(parent_path.as_str())
                    .map(|f| (parent_path, *f))
            })
            .flat_map(|(parent_path, file)| {
                external_mods(&file.items)
                    .into_iter()
                    .flat_map(|e| resolver.resolve(parent_path, &e.enclosing, e.item))
                    .collect::<Vec<_>>()
            })
            .filter(|child| !set.contains(child))
            .collect();
        if new_children.is_empty() {
            break;
        }
        set.extend(new_children);
    }
}
