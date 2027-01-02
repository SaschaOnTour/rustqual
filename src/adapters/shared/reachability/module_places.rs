//! Which module each file is, and which names a module gives that no
//! analysed function answers: what IOSP's leaf reclassification needs to read
//! a path the way the compiler does.

use std::collections::{HashMap, HashSet};

use super::keys::module_of_key;
use super::walk_crate_tree;

/// A module: its crate root and its logical path.
pub(crate) type Module = (String, Vec<String>);

/// Where the module tree puts each file, and the foreign names of a module.
#[derive(Default)]
pub(crate) struct ModulePlaces {
    /// file → every module it is, one per crate root that mounts it (two
    /// where `lib.rs` and `main.rs` both declare it, or a `#[path]` twice).
    /// Logical: under `#[path = "imp_unix.rs"] mod imp` the file is `imp`.
    /// A file no crate root reaches (an example, a test, `build.rs`) is
    /// absent.
    pub files: HashMap<String, Vec<Module>>,
    /// (module, name) for a function an `extern` block declares there and a
    /// name a `pub use` there brings in from `std`, `core` or `alloc`: a path
    /// through that module calls nothing analysed. A re-export from
    /// anywhere else may be a sister crate's or a module the walk cannot
    /// place (`cfg_attr(path)`, a macro), so it is not counted.
    pub foreign: HashSet<(Module, String)>,
}

/// Build `ModulePlaces` from one walk of every crate's module tree.
/// Operation: passes over the placements, extern functions and re-exports,
/// own calls in closures.
pub(crate) fn module_places(
    parsed: &[(String, String, syn::File)],
    roots: &crate::adapters::shared::crate_roots::CrateRoots,
) -> ModulePlaces {
    let tree = walk_crate_tree(parsed, roots);
    let split = |key: &str| module_of_key(key);
    let mut places: HashMap<String, Vec<Module>> = HashMap::new();
    tree.placements.iter().for_each(|(key, file, _)| {
        places.entry(file.clone()).or_default().push(split(key));
    });
    // An inline module a file declares is a placement of that file too; the
    // file itself is the module no other placement of it is a prefix of.
    places.values_mut().for_each(|found| {
        let all = found.clone();
        found.retain(|(root, path)| {
            !all.iter()
                .any(|(r, p)| r == root && p.len() < path.len() && path.starts_with(p))
        });
        found.sort();
        found.dedup();
    });
    let externs = tree
        .foreign
        .iter()
        .map(|(key, name)| (split(key), name.clone()));
    let outside = tree
        .reexports
        .iter()
        .filter(|r| r.from_std)
        .map(|r| (split(&r.module), r.exported.clone()));
    ModulePlaces {
        files: places,
        foreign: externs.chain(outside).collect(),
    }
}
