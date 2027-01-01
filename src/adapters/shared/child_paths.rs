//! Resolving `mod name;` declarations to the file that implements them.
//!
//! One place owns rustc's file-layout rules. A module's children live in its
//! *module directory*: the declaring file's directory when that file is
//! `mod.rs` / `lib.rs` / `main.rs` or another crate root (a binary under
//! `src/bin/`, a test, example or bench target), otherwise a directory named after the
//! file's stem — extended by every inline `mod {}` block between the file's
//! top level and the declaration. `mod name;` is then `{dir}/{name}.rs` or
//! `{dir}/{name}/mod.rs`.
//!
//! `#[path = "…"]` overrides the name but not the base, and its base is where
//! the modules would be *without* the file's stem (rustc's `dir_path`): at a
//! file's top level the *file's own directory*, inside an inline block that
//! block's module directory. On an inline block, `#[path]` gives the
//! directory of its modules, joined to that same base. `..` and `.` segments are resolved, since the result is compared
//! against recorded paths as a string. A file a `#[path]` loads keeps its
//! modules beside it, as a `mod.rs` does.
//!
//! So where a file's modules are depends on how it is mounted, and a file
//! may be mounted both ways (a plain `mod` and a `#[path]`), each mount
//! compiling its own children. The resolver walks the module tree once with
//! each mount's way (`Beside`) and answers for a file with the children of
//! every way it is mounted. A `#[path]` is read in every build the `mod` is
//! in (`cfg_attr(test, path = …)`), each giving its file, on an inline block
//! too: each way through the blocks is followed with the builds it holds in.
//!
//! Every pass that needs the module tree (cfg-test classification, external
//! reachability) resolves through this, so the rules cannot drift apart.

use super::crate_roots::{is_any_crate_root, package_roots_among};
use super::path_attributes::{path_attributes, Builds};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// The parsed set as `(path, ast)` pairs.
pub(crate) type ParsedRefs<'a> = [(&'a str, &'a syn::File)];

/// How a file is mounted: `true` where it keeps its modules beside it (a
/// crate root, a file a `#[path]` loads), `false` where in a directory of
/// its name.
pub(crate) type Beside = bool;

/// One file a `mod` names: how that mounts it, and in which builds.
struct Child {
    file: String,
    beside: Beside,
    builds: Builds,
}

/// Resolves `mod name;` declarations to child file paths by probing the
/// candidate `{parent_dir}/{name}.rs` and `{parent_dir}/{name}/mod.rs`
/// locations against the set of known file paths.
pub(crate) struct ChildPathResolver<'a> {
    known_paths: HashSet<&'a str>,
    /// The files Cargo compiles as the root of a crate, which keep their
    /// modules beside them.
    crate_roots: HashSet<&'a str>,
    /// The ways each file is mounted, found by walking the module tree from
    /// the crate roots, then from each file nothing reached (mounted as it
    /// stands).
    mounts: HashMap<String, BTreeSet<Beside>>,
}

impl<'a> ChildPathResolver<'a> {
    /// Operation: two sets from the paths, own calls in closures.
    pub(crate) fn from_parsed(parsed: &'a ParsedRefs<'a>) -> Self {
        let paths = || parsed.iter().map(|(p, _)| *p);
        let packages = package_roots_among(paths());
        let is_root = |path: &&str| is_any_crate_root(path, &packages);
        let mut resolver = Self {
            known_paths: paths().collect(),
            crate_roots: paths().filter(is_root).collect(),
            mounts: HashMap::new(),
        };
        resolver.mounts = resolver.walked(parsed);
        resolver
    }

    /// The files Cargo compiles as the root of a crate.
    /// Operation: iteration.
    pub(crate) fn crate_roots(&self) -> impl Iterator<Item = &str> + '_ {
        self.crate_roots.iter().copied()
    }

    /// The ways each file is mounted: the crate roots beside, what their
    /// `mod`s name as each says, and so on; then each file nothing reached,
    /// as it stands, and what it names.
    /// Operation: worklist over the mounts, own calls in closures.
    fn walked(&self, parsed: &ParsedRefs<'_>) -> HashMap<String, BTreeSet<Beside>> {
        let files: HashMap<&str, &syn::File> = parsed.iter().map(|(p, f)| (*p, *f)).collect();
        let mut mounts: HashMap<String, BTreeSet<Beside>> = HashMap::new();
        let mut roots: Vec<&str> = self.crate_roots.iter().copied().collect();
        roots.sort_unstable();
        let mut open: Vec<(String, Beside)> =
            roots.into_iter().map(|r| (r.to_string(), true)).collect();
        let mut unreached: Vec<&str> = files.keys().copied().collect();
        unreached.sort_unstable();
        let mut unreached = unreached.into_iter();
        loop {
            while let Some((path, beside)) = open.pop() {
                if !mounts.entry(path.clone()).or_default().insert(beside) {
                    continue;
                }
                let Some(file) = files.get(path.as_str()) else {
                    continue;
                };
                for declared in super::cfg_test_files::external_mods(&file.items) {
                    let inline = &declared.enclosing;
                    let children = self.children(&path, beside, inline, declared.item);
                    open.extend(children.into_iter().map(|c| (c.file, c.beside)));
                }
            }
            match unreached.find(|path| !mounts.contains_key(*path)) {
                Some(path) => open.push((path.to_string(), false)),
                None => break,
            }
        }
        mounts
    }

    /// The ways `path` is mounted; a file the walk did not see stands as it
    /// is.
    /// Operation: lookup with a default.
    pub(crate) fn mounts_of(&self, path: &str) -> Vec<Beside> {
        match self.mounts.get(path) {
            Some(ways) => ways.iter().copied().collect(),
            None => vec![self.crate_roots.contains(path)],
        }
    }

    /// Resolve one `mod name;` in every way its file is mounted: the files it
    /// names in any build, once each. `enclosing` are the inline `mod {}`
    /// blocks between the declaring file's top level and this declaration,
    /// outermost first — empty for a declaration at the file's top level.
    /// Integration: delegation.
    pub(crate) fn resolve(
        &self,
        parent_path: &str,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
    ) -> Vec<String> {
        self.named_where(parent_path, enclosing, mod_item, |_| true)
    }

    /// The same, in a build with `test` only (`cfg_attr(test, path = …)`).
    /// Integration: delegation.
    pub(crate) fn resolve_test_only(
        &self,
        parent_path: &str,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
    ) -> Vec<String> {
        self.named_where(parent_path, enclosing, mod_item, |b| {
            b.with_test && !b.without_test
        })
    }

    /// The files one `mod name;` of a file mounted `beside` or not names in
    /// any build, each with how that mounts it.
    /// Operation: one map.
    pub(crate) fn resolve_mounted(
        &self,
        parent_path: &str,
        beside: Beside,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
    ) -> Vec<(String, Beside)> {
        let children = self.children(parent_path, beside, enclosing, mod_item);
        children.into_iter().map(|c| (c.file, c.beside)).collect()
    }

    /// The same, in a build without `test` only.
    /// Operation: filter and map.
    pub(crate) fn resolve_mounted_without_test(
        &self,
        parent_path: &str,
        beside: Beside,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
    ) -> Vec<(String, Beside)> {
        let children = self.children(parent_path, beside, enclosing, mod_item);
        let built = children.into_iter().filter(|c| c.builds.without_test);
        built.map(|c| (c.file, c.beside)).collect()
    }

    /// Whether `path` is the root of a crate.
    /// Operation: lookup.
    pub(crate) fn is_crate_root(&self, path: &str) -> bool {
        self.crate_roots.contains(path)
    }

    /// The files one `mod name;` names in the builds `taken` accepts, over
    /// every way its file is mounted, once each.
    /// Operation: union over the mounts, own calls in closures.
    fn named_where(
        &self,
        parent_path: &str,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
        taken: impl Fn(Builds) -> bool,
    ) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for beside in self.mounts_of(parent_path) {
            let children = self.children(parent_path, beside, enclosing, mod_item);
            for child in children.into_iter().filter(|c| taken(c.builds)) {
                if !found.contains(&child.file) {
                    found.push(child.file);
                }
            }
        }
        found
    }

    /// Resolve one `mod name;` of a file mounted `beside` or not: each file it
    /// may name, over the builds it is in, with how that mounts it. Each way
    /// through the inline blocks around it is followed with its builds.
    /// Operation: one candidate per place and way it names its file, own
    /// calls in closures.
    fn children(
        &self,
        parent_path: &str,
        beside: Beside,
        enclosing: &[&syn::ItemMod],
        mod_item: &syn::ItemMod,
    ) -> Vec<Child> {
        // A raw identifier names its file without the `r#`: `mod r#type`
        // lives in `type.rs`, `mod r#type { mod x; }` puts `x` under `type/`.
        let name = unraw(&mod_item.ident.to_string());
        let start = vec![Place::of_file(parent_path, beside)];
        let within = |places: Vec<Place>, block: &&syn::ItemMod| {
            places
                .iter()
                .flat_map(|place| place.within(block))
                .collect()
        };
        let places: Vec<Place> = enclosing.iter().fold(start, within);
        let ways = path_attributes(&mod_item.attrs);
        let named = |place: &Place, (explicit, builds): &(Option<String>, Builds)| {
            let builds = place.builds.and(*builds)?;
            let (file, beside) = match explicit {
                // A `#[path]` starts where the modules would be, without the
                // file's name (rustc's `dir_path`).
                Some(relative) => (
                    self.first_known(&[join_lexical(&place.dir, relative)])?,
                    true,
                ),
                None => {
                    let dir = place.modules_dir();
                    let candidates = [
                        join_lexical(&dir, &format!("{name}.rs")),
                        join_lexical(&dir.join(&name), "mod.rs"),
                    ];
                    let file = self.first_known(&candidates)?;
                    let beside = self.crate_roots.contains(file.as_str());
                    (file, beside)
                }
            };
            Some(Child {
                file,
                beside,
                builds,
            })
        };
        let per_place = |place: &Place| {
            let children = ways.iter().filter_map(|way| named(place, way));
            children.collect::<Vec<_>>()
        };
        places.iter().flat_map(per_place).collect()
    }

    /// The first candidate that names a file in the parsed set.
    /// Operation: lookup over the candidates, no own calls.
    fn first_known(&self, candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .find(|c| self.known_paths.contains(c.as_str()))
            .cloned()
    }
}

/// Where the modules of a scope go in the builds `builds`, as rustc's
/// `mod_dir_path` has it: `dir`, plus the name of a file still to add for a
/// file that keeps its modules in a directory of its name (`relative`),
/// which a `#[path]` on an inline block drops.
struct Place {
    dir: PathBuf,
    relative: Option<String>,
    builds: Builds,
}

impl Place {
    /// The top level of the file at `path`, mounted `beside` or not:
    /// `mod.rs` / `lib.rs` / `main.rs` and every file mounted beside (a
    /// crate root, a file a `#[path]` loads) keep their modules in their own
    /// directory, any other file in one named after its stem.
    /// Operation: path arithmetic, no own calls.
    fn of_file(path: &str, beside: Beside) -> Self {
        let file = Path::new(path);
        let stem = file.file_stem().map(|s| s.to_string_lossy().to_string());
        let own = stem.filter(|s| !beside && !matches!(s.as_str(), "mod" | "lib" | "main"));
        Self {
            dir: file.parent().unwrap_or(Path::new("")).to_path_buf(),
            relative: own,
            builds: Builds {
                with_test: true,
                without_test: true,
            },
        }
    }

    /// The directory the modules of this scope are in.
    /// Operation: path arithmetic, no own calls.
    fn modules_dir(&self) -> PathBuf {
        let mut dir = self.dir.clone();
        dir.extend(&self.relative);
        dir
    }

    /// The places inside the inline `block`, one per way it is in: its
    /// `#[path]` joined to `dir`, or its name to the modules' directory.
    /// Operation: one place per way, own calls in closures.
    fn within(&self, block: &syn::ItemMod) -> Vec<Place> {
        let name = unraw(&block.ident.to_string());
        let inside = |(explicit, builds): (Option<String>, Builds)| {
            let builds = self.builds.and(builds)?;
            let dir = match explicit {
                Some(path) => self.dir.join(path),
                None => self.modules_dir().join(&name),
            };
            Some(Place {
                dir,
                relative: None,
                builds,
            })
        };
        let ways = path_attributes(&block.attrs).into_iter();
        ways.filter_map(inside).collect()
    }
}

/// Join and resolve `.` / `..` textually: the result is compared against
/// recorded paths as a string, and `src/a/../shared/api.rs` never equals
/// `src/shared/api.rs`. Leading `..` segments are kept — dropping them could
/// fold a path that escapes the analysis root onto an unrelated file inside
/// it. Also normalises the separators `Path::join` produces on Windows.
/// Operation: fold over the segments, no own calls.
fn join_lexical(base: &Path, relative: &str) -> String {
    let joined = base.join(relative).to_string_lossy().replace('\\', "/");
    let mut out: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if matches!(out.last(), Some(last) if *last != "..") => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

/// A module name as it appears in a file path: `r#type` → `type`.
/// Operation: prefix strip, no own calls.
fn unraw(name: &str) -> String {
    name.strip_prefix("r#").unwrap_or(name).to_string()
}
