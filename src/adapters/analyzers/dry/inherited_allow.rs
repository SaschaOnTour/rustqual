//! The `dead_code` lint level a file inherits from the module that declares it.
//!
//! Rust resolves lint levels innermost-first and does not stop at a file
//! boundary: `#![allow(dead_code)]` at the top of `inner/mod.rs`, or
//! `#[allow(dead_code)] mod inner;` in the parent, covers everything the module
//! contains — including the declarations that live in its child *files*.
//!
//! `allow_scope` tracks the level within one file, which is where the
//! attributes it reads are. What it could not see is the level a file arrives
//! with, so a declaration the author had excused one level up was reported —
//! a false finding by DRY-002's and DRY-006's own documented rule, and the
//! expensive direction.
//!
//! The walk is the shared one (`shared::cfg_test_files::external_mods` +
//! `child_paths`), the same that propagates `#[cfg(test)]` down the module
//! tree, so the two cannot disagree about which file a `mod` names.

use std::collections::HashMap;

use super::allow_scope::{level_under, Levels};
use crate::adapters::shared::cfg_test_files::{external_mods, Beside, ChildPathResolver};

/// The level each file inherits, keyed by path. Absent means `Report` — a file
/// no module chain reaches inherits nothing.
pub(crate) type InheritedLevels = HashMap<String, Levels>;

/// Resolve the inherited level for every file in the parsed set.
/// Integration: resolver + fixpoint over the module tree.
pub(crate) fn inherited_levels(parsed: &[(String, String, syn::File)]) -> InheritedLevels {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    let resolver = ChildPathResolver::from_parsed(&refs);
    propagate(&refs, &resolver)
}

/// Push each mount's own effective level onto the files its `mod`
/// declarations name in that mount, until nothing changes. A file two
/// declarations name, or mounted two ways, gets the stricter of their levels,
/// whatever order they come in: rustc reports in the module that does not
/// allow. A crate root has nothing above it.
///
/// Bounded by the number of mounts, so a cyclic `#[path]` arrangement stops
/// rather than looping.
/// Operation: fixpoint over the declarations, own calls hidden in the closures.
fn propagate(refs: &[(&str, &syn::File)], resolver: &ChildPathResolver<'_>) -> InheritedLevels {
    let mut levels: HashMap<Mount, Levels> = HashMap::new();
    for _ in 0..=2 * refs.len() {
        let mut by_mount: HashMap<Mount, Levels> = HashMap::new();
        let mounts = refs.iter().flat_map(|(path, file)| {
            let ways = resolver.mounts_of(path).into_iter();
            ways.map(move |beside| ((path.to_string(), beside), *file))
        });
        for (mount, file) in mounts {
            let inherited = levels.get(&mount).copied().unwrap_or(Levels::REPORT);
            for (child, level) in named_by(resolver, &mount, file, inherited) {
                let kept = by_mount.entry(child).or_insert(level);
                *kept = kept.stricter(level);
            }
        }
        if by_mount == levels {
            break;
        }
        levels = by_mount;
    }
    by_file(levels, resolver)
}

/// A file with the way it is mounted.
type Mount = (String, Beside);

/// What the `mod`s of `file`, mounted as `mount` says and arriving with
/// `inherited`, name, each with the level it gets from them.
/// Operation: per declaration, the levels around it; own calls in closures.
fn named_by(
    resolver: &ChildPathResolver<'_>,
    mount: &Mount,
    file: &syn::File,
    inherited: Levels,
) -> Vec<(Mount, Levels)> {
    let own = level_under(inherited, &file.attrs);
    let (path, beside) = mount;
    external_mods(&file.items)
        .into_iter()
        .flat_map(|e| {
            // Each inline block around the declaration has its say.
            let around = e.enclosing.iter().map(|m| m.attrs.as_slice());
            let level = level_under(around.fold(own, level_under), &e.item.attrs);
            let children = resolver.resolve_mounted(path, *beside, &e.enclosing, e.item);
            children.into_iter().map(move |child| (child, level))
        })
        .collect()
}

/// The level each file inherits: the stricter of its mounts'; a crate root
/// has nothing above it.
/// Operation: fold over the mounts.
fn by_file(levels: HashMap<Mount, Levels>, resolver: &ChildPathResolver<'_>) -> InheritedLevels {
    let mut found = InheritedLevels::new();
    for ((file, _), level) in levels {
        let level = match resolver.is_crate_root(&file) {
            true => Levels::REPORT,
            false => level,
        };
        let kept = found.entry(file).or_insert(level);
        *kept = kept.stricter(level);
    }
    found
}
