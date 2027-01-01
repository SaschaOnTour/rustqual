//! Detection of `#[cfg(test)]`-reachable files across the parsed tree.
//!
//! This module identifies which source files are test-only — both those
//! declared directly with `#[cfg(test)] mod foo;` and their transitive
//! `mod` descendants. The dead-code and test-quality analyzers use the
//! resulting set to classify functions as test helpers rather than
//! production code.

use std::collections::HashSet;

/// Borrowed workspace slice shape. The test-file detector never needs
/// the source content (the middle `String` in the pipeline's parsed
/// tuple), just path + AST — so the internal helpers only take these.
/// Adapters (`collect_cfg_test_file_paths`) translate from their
/// richer tuple shape without cloning the ASTs.
pub(crate) use super::child_paths::{Beside, ChildPathResolver, ParsedRefs};
use super::crate_roots::package_roots_among;

/// Compute the set of source paths that are reachable only under
/// `#[cfg(test)]`. Combines direct hits with transitive propagation
/// through plain `mod name;` chains inside test-only files.
/// Also includes workspace-root `tests/**/*.rs` files, which Cargo
/// compiles exclusively as integration-test binaries.
pub(crate) fn collect_cfg_test_file_paths(
    parsed: &[(String, String, syn::File)],
) -> HashSet<String> {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    collect_cfg_test_file_paths_from_refs(&refs)
}

/// Borrowed variant for callers that don't have owned `syn::File`
/// tuples on hand (e.g. the architecture analyzer running over
/// `AnalysisContext`). Semantics identical to the owned form — the
/// detector never reads the source content String, only path + AST.
pub(crate) fn collect_cfg_test_file_paths_from_refs(parsed: &ParsedRefs<'_>) -> HashSet<String> {
    let resolver = ChildPathResolver::from_parsed(parsed);
    let mut set = direct_cfg_test_files(parsed, &resolver);
    set.extend(inner_cfg_test_files(parsed));
    let integration = integration_test_files(parsed);
    set.extend(integration.iter().cloned());
    propagate_cfg_test_through_plain_mods(parsed, &resolver, &mut set);
    let production = production_files(parsed, &resolver, &integration, &set);
    set.retain(|path| !production.contains(path));
    set
}

/// Whether a crate root is built without `test`: a library, a binary, an
/// example. A bench is built by the test harness, unless `Cargo.toml` says
/// otherwise, which rustqual does not read.
/// Operation: path comparisons.
fn is_build_root(root: &str) -> bool {
    let at = |file: &str| root == file || root.ends_with(&format!("/{file}"));
    let within = |dir: &str| root.starts_with(dir) || root.contains(&format!("/{dir}"));
    at("src/lib.rs") || at("src/main.rs") || within("src/bin/") || within("examples/")
}

/// The files a build without `test` compiles: the roots of the libraries and
/// binaries, and what they mount through `mod`s no `#[cfg(test)]` leaves out,
/// down to a file that says `#![cfg(test)]`. A file a test mounts as well
/// (`#[path = "../src/support.rs"] mod support;`) is still one of them, a
/// root too where a file of its own package mounts it; a package inside the
/// tests of another (`integration`) or one only another package's test
/// mounts (`testdata/pkg/src/lib.rs`: a fixture) is none.
/// Operation: worklist over the module tree, own calls in closures.
fn production_files(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
    integration: &HashSet<String>,
    tests: &HashSet<String>,
) -> HashSet<String> {
    let files: std::collections::HashMap<&str, &syn::File> =
        parsed.iter().map(|(p, f)| (*p, *f)).collect();
    let in_test_build = |path: &str| {
        files
            .get(path)
            .is_none_or(|f| super::cfg_test::has_cfg_test(&f.attrs))
    };
    let own = mounted_by_own_package(parsed, resolver);
    let no_fixture = |root: &str| !tests.contains(root) || own.contains(root);
    let is_production_root = |root: &&str| {
        is_build_root(root)
            && !integration.contains(*root)
            && !in_test_build(root)
            && no_fixture(root)
    };
    // Each file with the way it is mounted: its modules depend on it.
    let mut open: Vec<(String, Beside)> = resolver
        .crate_roots()
        .filter(is_production_root)
        .map(|root| (root.to_string(), true))
        .collect();
    let mut seen: HashSet<(String, Beside)> = open.iter().cloned().collect();
    let in_production =
        |e: &ExternalMod<'_>| !e.under_cfg_test && !super::cfg_test::has_cfg_test(&e.item.attrs);
    while let Some((path, beside)) = open.pop() {
        let Some(file) = files.get(path.as_str()) else {
            continue;
        };
        let mods = external_mods(&file.items).into_iter().filter(in_production);
        let children = mods.flat_map(|e| {
            resolver.resolve_mounted_without_test(&path, beside, &e.enclosing, e.item)
        });
        for child in children
            .filter(|(child, _)| !in_test_build(child))
            .collect::<Vec<_>>()
        {
            if seen.insert(child.clone()) {
                open.push(child);
            }
        }
    }
    let found = seen.into_iter().map(|(path, _)| path);
    found.collect()
}

/// The crate roots a file of their own package mounts by a `mod`.
/// Operation: filter over the declarations, own calls in closures.
fn mounted_by_own_package(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
) -> HashSet<String> {
    let packages = package_roots(parsed);
    let package_of = |path: &str| {
        let holding = packages
            .iter()
            .filter(|p| p.is_empty() || path.starts_with(&format!("{p}/")));
        holding.max_by_key(|p| p.len()).cloned()
    };
    let mut found = HashSet::new();
    for (path, file) in parsed {
        for e in external_mods(&file.items) {
            let children = resolver.resolve(path, &e.enclosing, e.item).into_iter();
            let own = children.filter(|child| {
                resolver.is_crate_root(child) && package_of(child) == package_of(path)
            });
            found.extend(own);
        }
    }
    found
}

/// Files with a top-level `#![cfg(test)]` inner attribute — the Rust
/// convention for "this whole file is test-only", commonly used on
/// companion `*_tests.rs` files linked via `#[path]` redirects.
/// Operation: iterates parsed files checking file-level attrs.
fn inner_cfg_test_files(parsed: &ParsedRefs<'_>) -> HashSet<String> {
    parsed
        .iter()
        .filter(|(_, file)| super::cfg_test::has_cfg_test(&file.attrs))
        .map(|(path, _)| path.to_string())
        .collect()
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

/// Directory prefixes that are genuine Cargo package roots in the parsed
/// tree: every directory that holds a crate-root file. `""` denotes the
/// analysis-root crate. Which files count as roots is decided by the shared
/// [`crate_root_of`] — so a directory merely *containing* a `src/` subtree
/// (without a crate root) does not qualify.
/// Operation: filter_map over parsed paths, own call hidden in the closure.
pub(crate) fn package_roots(parsed: &ParsedRefs<'_>) -> HashSet<String> {
    package_roots_among(parsed.iter().map(|(path, _)| *path))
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
fn integration_test_files(parsed: &ParsedRefs<'_>) -> HashSet<String> {
    let roots = package_roots(parsed);
    parsed
        .iter()
        .map(|(path, _)| *path)
        .filter(|p| is_integration_test_path(p, &roots))
        .map(String::from)
        .collect()
}

/// The files of a package's `tests/` directory that no test target mounts.
/// Cargo builds `tests/<name>.rs` and `tests/<name>/main.rs` as test targets,
/// together with the modules they declare; anything else there (the inputs
/// of trybuild or compiletest, each a program of its own, unused items often
/// the point of it) is no code of the package, unless another crate root
/// mounts it. A test target declared with
/// another `path` in `Cargo.toml` is among them, which only withholds findings.
/// Operation: the targets, their modules, the rest, own calls in closures.
pub(crate) fn unmounted_test_files(parsed: &ParsedRefs<'_>) -> HashSet<String> {
    let roots = package_roots(parsed);
    let resolver = ChildPathResolver::from_parsed(parsed);
    let all = integration_test_files(parsed);
    let is_target = |path: &&String| is_test_target(path, &roots);
    let mut mounted: HashSet<String> = all.iter().filter(is_target).cloned().collect();
    // What a crate root outside `tests/` mounts (`#[path = "../tests/x.rs"]
    // mod x;` in a library's unit tests) is compiled too; a package inside
    // `tests/` is a fixture, its roots no targets.
    let outside = resolver.crate_roots().filter(|root| !all.contains(*root));
    mounted.extend(outside.map(str::to_string));
    propagate_cfg_test_through_plain_mods(parsed, &resolver, &mut mounted);
    all.difference(&mounted).cloned().collect()
}

/// Whether Cargo builds `path` as a test target: `tests/<name>.rs` or
/// `tests/<name>/main.rs` of the outermost package whose `tests/` holds it. A
/// package inside another one's `tests/` (a fixture project) has no targets
/// of its own there; its files are inputs of the outer package's tests.
/// Operation: owner lookup, then the shape of the rest.
fn is_test_target(path: &str, package_roots: &HashSet<String>) -> bool {
    let Some(owner) = tests_dir_owners(path).find(|owner| package_roots.contains(*owner)) else {
        return false;
    };
    let rest = match owner.is_empty() {
        true => path,
        false => &path[owner.len() + 1..],
    };
    let tail = rest.strip_prefix("tests/").unwrap_or_default();
    match tail.split_once('/') {
        None => tail.ends_with(".rs"),
        Some((_, file)) => file == "main.rs",
    }
}

/// One out-of-line `mod name;` a file declares, with what locating and
/// classifying it needs: the inline `mod {}` chain enclosing it, and whether
/// any block in that chain carries `#[cfg(test)]`.
///
/// Shared rather than private because two things propagate down the same
/// module tree: test context, and the `dead_code` lint level (`dry`'s
/// `inherited_allow`). One walk, so the two cannot disagree about which file a
/// `mod` names.
pub(crate) struct ExternalMod<'a> {
    pub(crate) under_cfg_test: bool,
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
    mods_within(items, false, &[])
}

/// Integration: per-item delegation.
// qual:recursive
fn mods_within<'a>(
    items: &'a [syn::Item],
    under_cfg_test: bool,
    enclosing: &[&'a syn::ItemMod],
) -> Vec<ExternalMod<'a>> {
    items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Mod(m) => Some(m),
            _ => None,
        })
        .flat_map(|m| mod_declarations(m, under_cfg_test, enclosing))
        .collect()
}

/// One `mod` item: an out-of-line declaration is itself the result; an inline
/// block contributes what its body declares, one level deeper — and passes its
/// own `#[cfg(test)]` down, because the attribute covers everything inside.
/// Operation: selects between the two shapes, own calls hidden in the closures.
// qual:recursive
fn mod_declarations<'a>(
    m: &'a syn::ItemMod,
    under_cfg_test: bool,
    enclosing: &[&'a syn::ItemMod],
) -> Vec<ExternalMod<'a>> {
    let declaration = || {
        vec![ExternalMod {
            under_cfg_test,
            enclosing: enclosing.to_vec(),
            item: m,
        }]
    };
    let descend = |inner: &'a [syn::Item]| {
        let enclosing = [enclosing, &[m]].concat();
        mods_within(
            inner,
            under_cfg_test || super::cfg_test::has_cfg_test(&m.attrs),
            &enclosing,
        )
    };
    m.content
        .as_ref()
        .map_or_else(declaration, |(_, inner)| descend(inner))
}

/// Files referenced by an explicit `#[cfg(test)] mod foo;` in a parent file —
/// including one nested in an inline `mod {}` block, or covered by a
/// `#[cfg(test)]` on such a block.
fn direct_cfg_test_files(
    parsed: &ParsedRefs<'_>,
    resolver: &ChildPathResolver<'_>,
) -> HashSet<String> {
    let is_cfg_test =
        |e: &ExternalMod<'_>| e.under_cfg_test || super::cfg_test::has_cfg_test(&e.item.attrs);
    // A file only a test build's `cfg_attr(test, path = …)` names is one too.
    let named = |path: &str, e: &ExternalMod<'_>| match is_cfg_test(e) {
        true => resolver.resolve(path, &e.enclosing, e.item),
        false => resolver.resolve_test_only(path, &e.enclosing, e.item),
    };
    parsed
        .iter()
        .flat_map(|(path, file)| {
            external_mods(&file.items)
                .into_iter()
                .flat_map(|e| named(path, &e))
                .collect::<Vec<_>>()
        })
        .collect()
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
