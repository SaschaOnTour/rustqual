//! The builds a file is compiled in and the `dead_code` lint level it
//! inherits from the modules that declare it.
//!
//! Rust resolves lint levels innermost-first and does not stop at a file
//! boundary: `#![allow(dead_code)]` at the top of `inner/mod.rs`, or
//! `#[allow(dead_code)] mod inner;` in the parent, covers everything the module
//! contains — including the declarations that live in its child *files*.
//! And it reports only in builds a file is compiled in:
//! `#[cfg(not(test))] #[cfg_attr(not(test), allow(dead_code))] mod real;`
//! excuses all of `real.rs`.
//!
//! `allow_scope` tracks the level within one file, which is where the
//! attributes it reads are. What it could not see is the level a file arrives
//! with, so a declaration the author had excused one level up was reported —
//! a false finding by DRY-002's and DRY-006's own documented rule, and the
//! expensive direction.
//!
//! The walk is the shared one (`shared::mount_conditions`), the same that
//! decides which files are test code, so the two cannot disagree about which
//! file a `mod` names.

use std::collections::HashMap;

use crate::adapters::shared::cfg_test_files::{mount_conditions, ChildPathResolver};
use crate::adapters::shared::crate_roots::CrateRoots;
use crate::adapters::shared::mount_conditions::Arrival;

/// Each file's builds and inherited level, keyed by path, at its top before
/// its own inner attributes.
pub(crate) type InheritedLevels = HashMap<String, Arrival>;

/// Resolve the arrival of every file in the parsed set.
/// Integration: resolver + walk over the module tree.
pub(crate) fn inherited_levels(
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> InheritedLevels {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    let resolver = ChildPathResolver::from_parsed(&refs, roots);
    let conditions = mount_conditions(&refs, &resolver, roots);
    let arrival = |(path, _): &(&str, &syn::File)| (path.to_string(), conditions.of_file(path));
    refs.iter().map(arrival).collect()
}
