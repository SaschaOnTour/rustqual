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

use std::collections::{HashMap, HashSet};

use crate::adapters::source::cargo_metadata::{CargoPackage, CargoTargets, TargetKind};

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

/// The crate roots of one analysis and what each is built as: from `cargo
/// metadata` for every file of a package it lists, from the path rules
/// above for the rest (a nested project it does not list, or no metadata).
#[derive(Debug, Default, Clone)]
pub(crate) struct CrateRoots {
    /// Each root and the kinds it is built as.
    roots: HashMap<String, Vec<TargetKind>>,
    /// The package directories (`""` for the analysis root).
    packages: HashSet<String>,
    /// The directories of the packages metadata lists.
    listed: HashSet<String>,
    /// The `dead_code` level each listed package's `[lints]` gives.
    lints: HashMap<String, String>,
    /// Each root metadata lists, with the `dead_code` level of the package
    /// declaring it (`None` where it gives none; of several that differ, the
    /// most permissive): it decides for that file before any folder.
    declared: HashMap<String, Option<String>>,
    /// The crate names of the libraries, and the directory names of those
    /// the path rules find.
    libraries: HashSet<String>,
    /// In a run over one file metadata answers for: its name, and its path
    /// from its package's folder.
    alone: Option<(String, String)>,
}

impl CrateRoots {
    /// The roots among `paths`, with what `cargo` says where it says it.
    /// Integration: the package sets, then the roots and the names.
    pub(crate) fn of<'a>(
        paths: impl Iterator<Item = &'a str> + Clone,
        cargo: Option<&CargoTargets>,
    ) -> Self {
        let listed_packages = cargo.map_or(&[][..], |cargo| cargo.packages.as_slice());
        let listed_roots = listed_roots(listed_packages);
        // A file cargo lists as a target is that target, whatever its path
        // looks like: `[[test]] path = "checks/src/lib.rs"` makes no package
        // `checks`.
        let unlisted = paths
            .clone()
            .filter(|path| !listed_roots.contains_key(path));
        // A package the path rules guess where no manifest stands is none.
        let manifests = cargo.and_then(|cargo| cargo.manifest_dirs.as_ref());
        let on_disk = |dir: &String| manifests.is_none_or(|dirs| dirs.contains(dir));
        let by_paths: HashSet<String> = package_roots_among(unlisted)
            .into_iter()
            .filter(on_disk)
            .collect();
        let listed: HashSet<String> = listed_packages
            .iter()
            .filter_map(|p| p.dir.clone())
            .collect();
        let packages: HashSet<String> = by_paths.union(&listed).cloned().collect();
        let places = Places {
            packages: &packages,
            listed: &listed,
            by_paths: &by_paths,
        };
        let (roots, guessed) = places.roots(paths, &listed_roots);
        let libraries = library_names(listed_packages, &roots, &guessed);
        let lints = listed_packages
            .iter()
            .filter_map(|p| Some((p.dir.clone()?, p.dead_code.clone()?)));
        Self {
            lints: lints.collect(),
            declared: declared_lints(listed_packages),
            libraries,
            roots,
            packages,
            listed,
            alone: cargo.and_then(|cargo| cargo.alone.clone()),
        }
    }

    /// The roots among the parsed files, with what `cargo` says.
    /// Trivial: the paths of the files.
    pub(crate) fn of_parsed(
        parsed: &[(String, String, syn::File)],
        cargo: Option<&CargoTargets>,
    ) -> Self {
        Self::of(parsed.iter().map(|(path, _, _)| path.as_str()), cargo)
    }

    /// Whether cargo builds `path` as the root of a crate.
    /// Operation: lookup.
    pub(crate) fn is_root(&self, path: &str) -> bool {
        self.roots.contains_key(path)
    }

    /// Whether `path` is the root of a library or a binary, the two kinds a
    /// module tree is walked from for what is nameable outside.
    /// Operation: lookup.
    pub(crate) fn root_kind(&self, path: &str) -> Option<CrateRootKind> {
        let kinds = self.roots.get(path)?;
        let is = |kind| kinds.contains(&kind);
        match (is(TargetKind::Lib), is(TargetKind::Bin)) {
            (true, _) => Some(CrateRootKind::Lib),
            (false, true) => Some(CrateRootKind::Bin),
            _ => None,
        }
    }

    /// Whether a root is built without `test`: a library, a binary, an
    /// example, a build script. A test target and a bench are built by the
    /// test harness, with `test`.
    /// Operation: lookup.
    pub(crate) fn is_build_root(&self, path: &str) -> bool {
        let kinds = self.roots.get(path).map_or(&[][..], Vec::as_slice);
        let built = [
            TargetKind::Lib,
            TargetKind::Bin,
            TargetKind::Example,
            TargetKind::BuildScript,
        ];
        kinds.iter().any(|kind| built.contains(kind))
    }

    /// Whether `path` is the root of a build script and nothing else.
    /// Operation: lookup.
    pub(crate) fn is_build_script(&self, path: &str) -> bool {
        let kinds = self.roots.get(path).map_or(&[][..], Vec::as_slice);
        !kinds.is_empty() && kinds.iter().all(|kind| *kind == TargetKind::BuildScript)
    }

    /// Whether cargo builds `path` as a test target. Under the path rules:
    /// `tests/<name>.rs` or `tests/<name>/main.rs` of the outermost package
    /// whose `tests/` holds it (a package inside another one's `tests/` is a
    /// fixture, no targets of its own there).
    /// Operation: lookup, or the path rule.
    pub(crate) fn is_test_target(&self, path: &str) -> bool {
        match self.is_listed(path) {
            true => self
                .roots
                .get(path)
                .is_some_and(|k| k.contains(&TargetKind::Test)),
            false => is_test_target_by_path(path, &self.packages),
        }
    }

    /// Whether metadata decides for `path`: it lists it as a root, or a
    /// package it lists holds it.
    /// Operation: lookup.
    pub(crate) fn is_listed(&self, path: &str) -> bool {
        self.declared.contains_key(path)
            || nearest(path, &self.packages).is_some_and(|dir| self.listed.contains(dir))
    }

    /// The package directories (`""` for the analysis root).
    /// Operation: accessor.
    pub(crate) fn packages(&self) -> &HashSet<String> {
        &self.packages
    }

    /// The package that holds `path`: the nearest package directory above it.
    /// Operation: lookup.
    pub(crate) fn package_of(&self, path: &str) -> Option<&str> {
        nearest(path, &self.packages)
    }

    /// What the `[lints]` of the package declaring the root `path` say about
    /// `dead_code`, where metadata lists it; for another file, those of the
    /// package holding it.
    /// Operation: lookup.
    pub(crate) fn dead_code_lint(&self, path: &str) -> Option<&str> {
        if let Some(declared) = self.declared.get(path) {
            return declared.as_deref();
        }
        let package = self.package_of(path)?;
        self.lints.get(package).map(String::as_str)
    }

    /// The names of the workspace's libraries: their crate names, and the
    /// directory names of those the path rules find.
    /// Operation: accessor.
    pub(crate) fn libraries(&self) -> &HashSet<String> {
        &self.libraries
    }

    /// `path` as the rules of a package's folders read it: the one file of a
    /// run over one file by its path from its package's folder (it is named
    /// as given, `/abs/p/tests/it.rs` too), any other as it is.
    /// Operation: lookup.
    pub(crate) fn in_package<'p>(&'p self, path: &'p str) -> &'p str {
        match &self.alone {
            Some((name, inside)) if name == path => inside,
            _ => path,
        }
    }

    /// Whether metadata lists any package.
    /// Operation: emptiness check.
    pub(crate) fn listed_by_cargo(&self) -> bool {
        !self.listed.is_empty() || !self.declared.is_empty()
    }
}

/// The package directories an analysis knows, and which of them metadata
/// lists.
struct Places<'s> {
    packages: &'s HashSet<String>,
    listed: &'s HashSet<String>,
    by_paths: &'s HashSet<String>,
}

impl Places<'_> {
    /// Each root among `paths` with its kinds, and the paths the path rules
    /// decided (no listed package holds them).
    /// Operation: one pass, own calls in the arms.
    fn roots<'a>(
        &self,
        paths: impl Iterator<Item = &'a str>,
        listed_roots: &HashMap<&str, Vec<TargetKind>>,
    ) -> (HashMap<String, Vec<TargetKind>>, HashSet<String>) {
        let mut roots = HashMap::new();
        let mut guessed = HashSet::new();
        for path in paths {
            // A root metadata lists is what it says, whatever folder holds it.
            let declared = listed_roots.contains_key(path);
            let covered = declared
                || nearest(path, self.packages).is_some_and(|dir| self.listed.contains(dir));
            let kinds = match covered {
                true => listed_roots.get(path).cloned().unwrap_or_default(),
                false => path_kinds(path, self.by_paths),
            };
            if !covered {
                guessed.insert(path.to_string());
            }
            if !kinds.is_empty() {
                roots.insert(path.to_string(), kinds);
            }
        }
        (roots, guessed)
    }
}

/// Each root the listed packages name, with its kinds.
/// Operation: fold.
fn listed_roots(packages: &[CargoPackage]) -> HashMap<&str, Vec<TargetKind>> {
    let targets = packages.iter().flat_map(|p| &p.targets);
    targets.fold(HashMap::new(), |mut roots, target| {
        roots
            .entry(target.root.as_str())
            .or_default()
            .push(target.kind);
        roots
    })
}

/// The `dead_code` levels, the most permissive first.
const BY_LENIENCY: [&str; 5] = ["allow", "expect", "warn", "deny", "forbid"];

/// Each root the listed packages name, with the `dead_code` level of the
/// package declaring it. Where packages declaring one root give different
/// levels, the most permissive: which build each holds for is not kept, and
/// reporting by the stricter one reported what only the permissive build has
/// (a missed finding is the price).
/// Operation: fold.
fn declared_lints(packages: &[CargoPackage]) -> HashMap<String, Option<String>> {
    let targets = packages.iter().flat_map(|p| &p.targets);
    let mut levels: HashMap<String, Vec<Option<String>>> = HashMap::new();
    for target in targets {
        let entry = levels.entry(target.root.clone()).or_default();
        entry.push(target.dead_code.clone());
    }
    let leniency = |level: &Option<String>| {
        let level = level.as_deref().unwrap_or("warn");
        let known = BY_LENIENCY.iter().position(|l| *l == level);
        known.unwrap_or(BY_LENIENCY.len())
    };
    let one = |(root, levels): (String, Vec<Option<String>>)| {
        let level = levels.into_iter().min_by_key(leniency).flatten();
        (root, level)
    };
    levels.into_iter().map(one).collect()
}

/// The crate names of the listed libraries, and the directory names of the
/// libraries the path rules found (`guessed`).
/// Operation: two filters, own call in the closure.
fn library_names(
    packages: &[CargoPackage],
    roots: &HashMap<String, Vec<TargetKind>>,
    guessed: &HashSet<String>,
) -> HashSet<String> {
    let targets = packages.iter().flat_map(|p| &p.targets);
    let listed = targets
        .filter(|t| t.kind == TargetKind::Lib)
        .map(|t| t.name.clone());
    let directory = |(path, kinds): (&String, &Vec<TargetKind>)| {
        let (owner, kind) = crate_root_of(path)?;
        let lib = kind == CrateRootKind::Lib && kinds.contains(&TargetKind::Lib);
        lib.then(|| owner.rsplit('/').next().map(str::to_string))?
    };
    let guessed_roots = roots.iter().filter(|(path, _)| guessed.contains(*path));
    listed.chain(guessed_roots.filter_map(directory)).collect()
}

/// The nearest of `packages` at or above `path`.
/// Operation: filter, max.
fn nearest<'p>(path: &str, packages: &'p HashSet<String>) -> Option<&'p str> {
    let holding = packages.iter().filter(|dir| {
        dir.is_empty()
            || path
                .strip_prefix(dir.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
    });
    holding.max_by_key(|dir| dir.len()).map(String::as_str)
}

/// The kinds the path rules give `path`.
/// Operation: two lookups.
fn path_kinds(path: &str, packages: &HashSet<String>) -> Vec<TargetKind> {
    let root = crate_root_of(path).map(|(_, kind)| match kind {
        CrateRootKind::Lib => TargetKind::Lib,
        CrateRootKind::Bin => TargetKind::Bin,
    });
    let target = target_dir_of(path, packages).map(|dir| match dir {
        "tests" => TargetKind::Test,
        "examples" => TargetKind::Example,
        _ => TargetKind::Bench,
    });
    root.into_iter().chain(target).collect()
}

/// The path rule for a test target (see `CrateRoots::is_test_target`).
/// Operation: owner lookup, then the shape of the rest.
fn is_test_target_by_path(path: &str, packages: &HashSet<String>) -> bool {
    let owners = path.char_indices().filter_map(|(i, _)| {
        let at_segment_start = i == 0 || path.as_bytes()[i - 1] == b'/';
        let owner = match i {
            0 => "",
            _ => &path[..i - 1],
        };
        (at_segment_start && path[i..].starts_with("tests/")).then_some(owner)
    });
    let Some(owner) = owners.into_iter().find(|owner| packages.contains(*owner)) else {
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
