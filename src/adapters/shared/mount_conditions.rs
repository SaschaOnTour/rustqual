//! In which builds each file is compiled, and with which `dead_code` level
//! it arrives: one walk down the module tree from the crate roots.
//!
//! A root starts in the builds its target is built in (a library in every
//! one, a test target with `test`) at the level nothing excuses. A `mod`
//! passes on the builds and the level of where it stands, narrowed by its
//! own `cfg`s and lint attributes, those of the inline blocks around it, and
//! the way it names the file (`cfg_attr(test, path = "mock.rs")` mounts
//! `mock.rs` with `test`, the file of its name without). So a file only a
//! test build's `mod` reaches is test code, and a file a library mounts too
//! is production code, whatever else mounts it. A file mounted twice is
//! each mount: compiled where either is, excused only where each excuses it
//! (rustc reports in the module that does not allow).
//!
//! A crate root mounted as a module too is both: its own target starts it
//! at its own level (a test target's `allow` does not reach the other).
//! A file nothing mounts stands alone, in the builds `start` gives it.

use std::collections::HashMap;

use super::cfg_formula::{Formula, TEST};
use super::cfg_test::present;
use super::cfg_test_files::external_mods;
use super::child_paths::{stands_alone, Beside, ChildPathResolver, ParsedRefs};
use super::lint_levels::Levels;

/// How often a mount may widen before it is taken as there in every build,
/// at the level nothing excuses: conditions over more atoms than are tried
/// together may seem to widen on every round.
const MOST_ROUNDS: usize = 16;

/// Where a file (or one mount of it) is compiled, at its top before its own
/// inner attributes, and its level there; the level holds wherever the
/// file is not, so two can be joined.
#[derive(Clone, Debug)]
pub(crate) struct Arrival {
    pub(crate) present: Formula,
    pub(crate) levels: Levels,
}

impl Arrival {
    /// Nowhere: what joins to anything as that thing.
    const NOWHERE: Self = Self {
        present: Formula::False,
        levels: Levels::REPORT,
    };

    /// In every build, at the level nothing excuses: a file no walk saw.
    /// Trivial: construction.
    pub(crate) fn everywhere() -> Self {
        starting(Formula::True, &Levels::REPORT)
    }

    /// Both: compiled where either is, excused where each is.
    /// Operation: two joins.
    fn joined(&self, other: &Arrival) -> Arrival {
        Arrival {
            present: self.present.clone().or(other.present.clone()),
            levels: (self.levels.within(&self.present)).both(&other.levels.within(&other.present)),
        }
    }

    /// Whether `wider` is there in a build this is not, or leaves a build
    /// unexcused that this excuses.
    /// Operation: two questions.
    fn widened_by(&self, wider: &Arrival) -> bool {
        let new = wider.present.clone().and(self.present.clone().not());
        new.can_hold() || !self.levels.same_as(&wider.levels)
    }
}

/// Every mount's arrival.
pub(crate) struct MountConditions {
    by_mount: HashMap<(String, Beside), Arrival>,
}

impl MountConditions {
    /// Walk the module tree from the crate roots, each starting in the
    /// builds `start` gives it, then from each file nothing reached.
    /// Operation: worklist over the mounts, own calls in closures.
    pub(crate) fn walk(
        parsed: &ParsedRefs<'_>,
        resolver: &ChildPathResolver<'_>,
        start: impl Fn(&str) -> Arrival,
    ) -> Self {
        let files: HashMap<&str, &syn::File> = parsed.iter().map(|(p, f)| (*p, *f)).collect();
        let mut walk = Walk {
            files,
            resolver,
            by_mount: HashMap::new(),
            rounds: HashMap::new(),
            open: Vec::new(),
        };
        let mut roots: Vec<&str> = resolver.crate_roots().collect();
        roots.sort_unstable();
        for root in roots {
            walk.arrive((root.to_string(), true), start(root));
        }
        walk.run();
        for path in resolver.alone_first(parsed) {
            let reached = walk.by_mount.keys().any(|(file, _)| file == path);
            if !reached {
                walk.arrive((path.to_string(), stands_alone(path)), start(path));
                walk.run();
            }
        }
        Self {
            by_mount: walk.by_mount,
        }
    }

    /// Where `path` is compiled and its level, over all its mounts; a file
    /// the walk did not see is there in every build.
    /// Operation: fold over the mounts.
    pub(crate) fn of_file(&self, path: &str) -> Arrival {
        let mounts = self.by_mount.iter().filter(|((file, _), _)| file == path);
        let found = mounts.fold(Arrival::NOWHERE, |found, (_, a)| found.joined(a));
        match self.by_mount.keys().any(|(file, _)| file == path) {
            true => found,
            false => Arrival::everywhere(),
        }
    }

    /// Whether the file at `path`, with its inner attributes, is there in
    /// test builds only.
    /// Operation: two questions.
    pub(crate) fn is_test_file(&self, path: &str, file: &syn::File) -> bool {
        let present = self.of_file(path).present.and(present(&file.attrs));
        let without_test = present.clone().and(Formula::atom(TEST).not());
        present.can_hold() && without_test.never_holds()
    }
}

/// A start in the builds `present`, at the level nothing excuses.
/// Operation: construction.
pub(crate) fn starting(present: Formula, levels: &Levels) -> Arrival {
    let levels = levels.within(&present);
    Arrival { present, levels }
}

/// The walk in progress.
struct Walk<'a, 'r> {
    files: HashMap<&'a str, &'a syn::File>,
    resolver: &'r ChildPathResolver<'a>,
    by_mount: HashMap<(String, Beside), Arrival>,
    rounds: HashMap<(String, Beside), usize>,
    open: Vec<(String, Beside)>,
}

impl Walk<'_, '_> {
    /// `mount` is reached as `arrival`: joined to what it had, and walked
    /// again if that widened it.
    /// Operation: join and compare, no own calls but the two.
    fn arrive(&mut self, mount: (String, Beside), arrival: Arrival) {
        let known = self.by_mount.get(&mount).cloned();
        let joined = known
            .as_ref()
            .map_or(arrival.clone(), |k| k.joined(&arrival));
        let widened = known.as_ref().is_none_or(|k| k.widened_by(&joined));
        if !widened {
            return;
        }
        let rounds = self.rounds.entry(mount.clone()).or_default();
        *rounds += 1;
        let joined = match *rounds > MOST_ROUNDS {
            true => starting(Formula::True, &Levels::REPORT),
            false => joined,
        };
        if *rounds <= MOST_ROUNDS + 1 {
            self.by_mount.insert(mount.clone(), joined);
            self.open.push(mount);
        }
    }

    /// Walk every open mount: what its `mod`s name arrives from it.
    /// Operation: worklist, own calls in closures.
    fn run(&mut self) {
        while let Some(mount) = self.open.pop() {
            let Some(file) = self.files.get(mount.0.as_str()).copied() else {
                continue;
            };
            let arrival = self.by_mount[&mount].clone();
            let inside = Arrival {
                present: arrival.present.and(present(&file.attrs)),
                levels: arrival.levels.under(&file.attrs),
            };
            for declared in external_mods(&file.items) {
                let blocks = declared.enclosing.iter().map(|m| m.attrs.as_slice());
                let levels = blocks.fold(inside.levels.clone(), |l, attrs| l.under(attrs));
                let levels = levels.under(&declared.item.attrs);
                let (path, beside) = (&mount.0, mount.1);
                let children =
                    self.resolver
                        .children(path, beside, &declared.enclosing, declared.item);
                for child in children {
                    let present = inside.present.clone().and(child.builds);
                    let levels = levels.within(&present);
                    self.arrive((child.file, child.beside), Arrival { present, levels });
                }
            }
        }
    }
}
