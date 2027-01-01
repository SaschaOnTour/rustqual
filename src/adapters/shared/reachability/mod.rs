//! Can an item be named from *outside* its crate?
//!
//! `// qual:api` exists to excuse an entry point whose callers live outside the
//! analysed code. That excuse only makes sense for items an outside consumer
//! can actually reach: `pub`, behind an unbroken chain of `pub mod`, in a
//! library crate. An item behind a private `mod` is unreachable no matter how
//! many `pub` keywords it carries — a `qual:api` there is a category error.
//!
//! The derivation is pure `.rs`-set analysis (no `Cargo.toml`, matching the
//! rest of rustqual): one walk starts at every crate root
//! (`shared::crate_roots`), follows `mod` declarations through the shared
//! layout rules (`shared::child_paths`) and gathers the visibility and
//! `pub use` facts (`collect`); this module closes over them — `pub mod`
//! links, glob preludes, and re-export chains including renames.
//!
//! **The bias is deliberate: every uncertainty resolves to *reachable*.** The
//! consumer reports a marker as "never applied" when an item is unreachable,
//! so a wrong "unreachable" would demand deleting a marker that is still doing
//! its job. Missing a re-export costs a finding; inventing one costs trust.
//!
//! **Known limit, in that safe direction (issue #40):** items are identified
//! by `(file, name)`. Two same-named functions in *different inline modules of
//! one file* — say a `pub` one in `mod shown` and a private one in
//! `mod hidden` — are indistinguishable, so the public one makes the private
//! one look reachable and a stale marker on it goes unreported. Fixing this
//! needs a qualified item key threaded through `DeclaredFunction` and the
//! analyzers that share it; that is its own piece of work, and its payoff is
//! capped anyway because call sites are recorded by last path segment (see
//! `dry::call_targets`), so declarations alone cannot attribute a call.

mod collect;
mod keys;
mod module_places;

use std::collections::{HashMap, HashSet};

use crate::adapters::shared::child_paths::ParsedRefs;
use crate::adapters::shared::crate_roots::CrateRootKind;
use crate::adapters::shared::crate_roots::CrateRoots;
use collect::{walk_from, GlobUse, ModuleTree, ReexportUse};
pub(crate) use module_places::{module_places, Module, ModulePlaces};

/// Which items a consumer outside the crate can name.
pub(crate) struct ExternalReach {
    /// Files whose module chain is `pub` all the way to a library root.
    reachable_files: HashSet<String>,
    /// `(file, fn-name)` pairs that are `pub` through their whole chain.
    pub_items: HashSet<(String, String)>,
    /// `(file, name)` pairs a `pub use path::Name` exposes.
    reexported_items: HashSet<(String, String)>,
    /// Files whose `pub` items are all exposed by a `pub use path::*`.
    glob_reexported_files: HashSet<String>,
    /// Files the walk never reached from any library root — no module tree
    /// claims them, so nothing can be concluded and they count as reachable.
    unknown_files: HashSet<String>,
    /// `(file, method)` for methods whose owning type is reachable. Resolved
    /// after the other closures, because "is the owner reachable" is the
    /// question those answer.
    reachable_methods: HashSet<(String, String)>,
}

impl ExternalReach {
    /// True when `name` in `file` can be named from outside the crate.
    /// Integration: combines the tree, visibility and re-export facts.
    pub(crate) fn is_externally_reachable(&self, file: &str, name: &str) -> bool {
        let item = (file.to_string(), name.to_string());
        if self.unknown_files.contains(file)
            || self.reexported_items.contains(&item)
            || self.reachable_methods.contains(&item)
        {
            return true;
        }
        let is_pub = self.pub_items.contains(&item);
        if self.glob_reexported_files.contains(file) {
            return is_pub;
        }
        is_pub && self.reachable_files.contains(file)
    }
}

/// Where the module tree puts each file, and which files sit behind a cfg.
#[derive(Default)]
pub(crate) struct FilePlaces {
    /// file → every logical place, (crate root, top-level module), the module
    /// empty for a crate root itself. Logical, not physical: under
    /// `#[path = "types.rs"] mod a` the file `types.rs` is module `a`, and so
    /// is a child it declares. *Every* place is kept — a file mounted twice,
    /// at any depth, a module declared twice under exclusive cfgs, and the
    /// inline modules a file declares (lib.rs holding `mod a { … }` is also at
    /// `a`) — because the consumer asks "could these two share a module", and
    /// over-answering yes can only withhold a finding. Sorted, so the answer
    /// never depends on hash or declaration order.
    pub places: HashMap<String, Vec<(String, String)>>,
    /// Files reached through any `cfg`-gated `mod`, or carrying `#![cfg]` —
    /// by the module tree, `#[path]` and inline ancestors included, never by
    /// a name match. Reached gated once is gated: over-approximating only
    /// withholds a finding.
    pub gated: HashSet<String>,
}

/// Walk every crate's module tree.
/// Integration: resolver setup + per-root traversal.
fn walk_crate_tree(parsed: &[(String, String, syn::File)], roots: &CrateRoots) -> ModuleTree {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    walk_from(&refs, roots_to_walk(&refs, roots), roots)
}

/// The roots to walk, each with whether its tree is externally exposed.
/// Library roots are; binary roots are walked only so their files count as
/// known, since nothing in a binary is nameable from outside. Which files are
/// roots at all is `CrateRoots`' answer — a file it does not claim (say
/// `src/bin/tools/helper.rs`) starts no walk and stays unknown.
/// Operation: filter over the parsed paths, own call hidden in the closure.
fn roots_to_walk<'a>(refs: &ParsedRefs<'a>, roots: &CrateRoots) -> Vec<(&'a str, bool)> {
    refs.iter()
        .map(|(p, _)| *p)
        .filter_map(|p| {
            roots
                .root_kind(p)
                .map(|kind| (p, kind == CrateRootKind::Lib))
        })
        .collect()
}

/// Build `FilePlaces` from one walk of every crate's module tree. Files no
/// crate root reaches are absent from both.
/// Operation: one pass over the placements, then a sort.
pub(crate) fn file_places(
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> FilePlaces {
    let mut out = FilePlaces::default();
    walk_crate_tree(parsed, roots)
        .placements
        .into_iter()
        .for_each(|(key, file, gated)| {
            let (root, path) = key.split_once('|').unwrap_or((key.as_str(), ""));
            let top = path.split("::").find(|s| !s.is_empty()).unwrap_or("");
            if gated {
                out.gated.insert(file.clone());
            }
            out.places
                .entry(file)
                .or_default()
                .push((root.to_string(), top.to_string()));
        });
    out.places.values_mut().for_each(|found| {
        found.sort();
        found.dedup();
    });
    out
}

/// The files that are several modules: `mod proto;` in `lib.rs` and in
/// `main.rs`, one `#[path]` twice, or a plain `mod` and a `#[path]` in a test
/// target. `crate::` or `super::` is another in each.
/// Operation: filter, own call in the closure.
pub(crate) fn shared_files(
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> HashSet<String> {
    let mounts = || walk_every_crate_tree(parsed, roots).mounts;
    let shared = mounts().into_iter().filter(|(_, mounts)| *mounts > 1);
    shared.map(|(file, _)| file).collect()
}

/// Walk the module tree of every crate root, test, example and bench
/// targets too, none of them exposed: for what asks how often a file is
/// mounted, which a test target may do twice.
/// Integration: the roots, then the walk.
fn walk_every_crate_tree(parsed: &[(String, String, syn::File)], roots: &CrateRoots) -> ModuleTree {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    let starts = refs.iter().map(|(p, _)| *p);
    let starts = starts.filter(|p| roots.is_root(p));
    walk_from(&refs, starts.map(|p| (p, false)).collect(), roots)
}

/// Build the reachability facts for the whole parsed set.
/// Integration: tree walk, then the glob / re-export closures.
pub(crate) fn compute_external_reach(
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> ExternalReach {
    let tree = walk_crate_tree(parsed, roots);
    let glob_reexported_files = resolve_globs(&tree.globs, &tree.modules, &tree.reachable_files);
    let reexported_items = resolve_reexports(
        &tree.reexports,
        &tree.modules,
        &tree.reachable_files,
        &glob_reexported_files,
    );
    let mut reach = ExternalReach {
        unknown_files: unwalked_files(parsed, &tree),
        reachable_files: tree.reachable_files,
        pub_items: tree.pub_items,
        reexported_items,
        glob_reexported_files,
        reachable_methods: HashSet::new(),
    };
    reach.reachable_methods = reachable_methods(&tree.methods, &reach);
    reach
}

/// The methods whose owning type an outside consumer can name. Asked after the
/// re-export closure, because a private module's type is reachable precisely
/// when something re-exports it — and then so is every method on it.
/// Integration: reachable-owner set, then a filter over the methods.
fn reachable_methods(
    methods: &[(String, String, String)],
    reach: &ExternalReach,
) -> HashSet<(String, String)> {
    let owners = reachable_owner_names(reach);
    methods
        .iter()
        .filter(|(_, owner, _)| owners.contains(owner.as_str()))
        .map(|(file, _, method)| (file.clone(), method.clone()))
        .collect()
}

/// Every type name an outside consumer can reach, without its file.
///
/// An inherent `impl` commonly sits in a different file from the type it is
/// for — one module per concern, the type declared in the parent. Asking
/// whether the owner is reachable *in the impl's file* answers no, because it
/// is not declared there. Matching by name alone is coarser than the rest of
/// this module and errs toward reachable, which is its stated direction: a
/// same-named type reachable elsewhere costs a missed finding, while the
/// file-scoped question costs a false "your marker could never work".
/// Operation: filter over the known items, own call in the closure.
fn reachable_owner_names(reach: &ExternalReach) -> HashSet<&str> {
    reach
        .pub_items
        .iter()
        .chain(reach.reexported_items.iter())
        .filter(|(file, name)| reach.is_externally_reachable(file, name))
        .map(|(_, name)| name.as_str())
        .collect()
}

/// Files no crate-root walk ever reached — a binary-only tree, an excluded
/// layout, a file outside any `mod` chain. Nothing can be concluded about
/// them, so they count as reachable rather than manufacturing a finding.
/// Operation: set difference over the parsed set.
fn unwalked_files(parsed: &[(String, String, syn::File)], tree: &ModuleTree) -> HashSet<String> {
    let walked: HashSet<&String> = tree.modules.values().collect();
    parsed
        .iter()
        .map(|(f, _, _)| f.clone())
        .filter(|f| !walked.contains(f))
        .collect()
}

/// Integration: seed + fixpoint over the glob edges.
fn resolve_globs(
    globs: &[GlobUse],
    modules: &HashMap<String, String>,
    reachable_files: &HashSet<String>,
) -> HashSet<String> {
    let targets = |g: &GlobUse| -> Vec<String> {
        g.targets
            .iter()
            .filter_map(|k| modules.get(k).cloned())
            .collect()
    };
    let mut queue: Vec<String> = globs
        .iter()
        .filter(|g| g.scope_is_pub && reachable_files.contains(&g.file))
        .flat_map(targets)
        .collect();
    let mut exposed: HashSet<String> = HashSet::new();
    while let Some(file) = queue.pop() {
        if !exposed.insert(file.clone()) {
            continue;
        }
        queue.extend(
            globs
                .iter()
                .filter(|g| g.scope_is_pub && g.file == file)
                .flat_map(targets),
        );
    }
    exposed
}

/// Integration: seed + fixpoint over the re-export edges.
fn resolve_reexports(
    reexports: &[ReexportUse],
    modules: &HashMap<String, String>,
    reachable_files: &HashSet<String>,
    glob_files: &HashSet<String>,
) -> HashSet<(String, String)> {
    let hops = |r: &ReexportUse| -> Vec<(String, String)> {
        r.targets
            .iter()
            .filter_map(|k| modules.get(k).cloned())
            .map(|f| (f, r.source.clone()))
            .collect()
    };
    let mut queue: Vec<(String, String)> = reexports
        .iter()
        .filter(|r| r.scope_is_pub)
        .filter(|r| reachable_files.contains(&r.file) || glob_files.contains(&r.file))
        .flat_map(hops)
        .collect();
    let mut exposed: HashSet<(String, String)> = HashSet::new();
    while let Some((file, name)) = queue.pop() {
        if !exposed.insert((file.clone(), name.clone())) {
            continue;
        }
        queue.extend(
            reexports
                .iter()
                .filter(|r| r.scope_is_pub && r.file == file && r.exported == name)
                .flat_map(hops),
        );
    }
    exposed
}
