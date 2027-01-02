//! Which declarations are *reachable*, not merely mentioned.
//!
//! A flat "does this name occur anywhere" set answers the wrong question as soon
//! as declarations refer to each other. `struct A { b: B }` next to
//! `struct B { a: Option<Box<A>> }` mentions both names, so both look used —
//! while nothing outside the pair can reach either. The same holds for a ring of
//! three, of four, of any size, and for the common real shape where the mutual
//! references sit in `impl` methods rather than in fields.
//!
//! Cycle length is therefore not a parameter to pick. What is needed is one
//! attribution — *which declaration made this reference* — and then a walk from
//! the roots: whatever the walk does not mark is dead, however tangled it is
//! among itself. That is how rustc's own `dead_code` lint works, and it is why
//! this is a graph rather than another special case.
//!
//! **Roots** are references made from code that is not itself a candidate: a
//! function body, a trait definition. Being `pub` is deliberately *not* a root
//! — a public type nobody in the workspace uses is exactly the finding, and a
//! library whose consumers live elsewhere says so with `// qual:api`.
//! Declarations that are exempt anyway (`#[allow(dead_code)]`, `qual:api`, a
//! leading `_`) are seeded as live, so what they name keeps its user.
//!
//! The two contexts stay apart, because "only tests use it" is a different
//! finding from "nothing uses it". A live production declaration passes its
//! `#[cfg(test)]` references on as test references; a declaration only tests
//! reach passes *everything* on as test references, since that is all its own
//! reachability amounts to.

use std::collections::{HashMap, HashSet};

use super::split_names::{ContextRefs, SplitNames};
use super::use_bindings::Implications;

/// Who refers to what.
#[derive(Debug, Default)]
pub(crate) struct ReferenceGraph {
    /// References made from outside any candidate declaration. These start the
    /// walk.
    pub(crate) roots: ContextRefs,
    /// Declaration name → what its own body refers to. Keyed by bare name, the
    /// same grain as the reference set itself: two same-named declarations pool,
    /// which can only keep something alive, never kill it.
    pub(crate) owners: HashMap<String, ContextRefs>,
    /// Per bucket (`None` for the roots), the names used *unqualified* there —
    /// the only ones that can consume what a `use` bound. See
    /// `ContextRefs::widen_by_implications`.
    heads: HashMap<Option<String>, ContextRefs>,
    /// What every `use` implied, kept for `widen` to apply. That comes last:
    /// the marker check takes "production refers to it" as its trigger, where
    /// a name pooled in by bare grain would call a working marker spent, so it
    /// reads what the graph held before (`UsedTypes::mentioned`).
    pub(crate) implied: Implications,
}

impl ReferenceGraph {
    /// Record that `owner` (or, for `None`, rooted code) refers to `name`.
    /// Integration: bucket lookup, then the insert.
    pub(crate) fn add(&mut self, owner: Option<&str>, in_test: bool, name: String) {
        self.bucket(owner).set(in_test).insert(name);
    }

    /// Record that `owner` uses `name` unqualified: a reference, and a head.
    /// Integration: the reference, then the head bucket's insert.
    pub(crate) fn add_head(&mut self, owner: Option<&str>, in_test: bool, name: String) {
        self.add(owner, in_test, name.clone());
        self.heads
            .entry(owner.map(str::to_string))
            .or_default()
            .set(in_test)
            .insert(name);
    }

    /// Make what production code attributes to each of `names` rooted: a
    /// type of test code alone owns no production code (a production build
    /// has no such type), so an `impl` of that name there is another type's,
    /// a foreign one (`impl Ext for Vec<u8>` beside a test `struct Vec`).
    /// Operation: move the production half of each bucket to the roots.
    pub(crate) fn root_production_of(&mut self, names: &HashSet<String>) {
        for name in names {
            let moved = self
                .owners
                .get_mut(name)
                .map(|refs| std::mem::take(&mut refs.production));
            self.roots.production.extend(moved.into_iter().flatten());
            let heads = self.heads.get_mut(&Some(name.clone()));
            let moved = heads.map(|refs| std::mem::take(&mut refs.production));
            let rooted = self.heads.entry(None).or_default();
            rooted.production.extend(moved.into_iter().flatten());
        }
    }

    /// Record everything `owner` (or rooted code) names.
    /// Integration: two merges.
    pub(crate) fn add_all(&mut self, owner: Option<&str>, names: &SplitNames) {
        self.bucket(owner).merge(&names.refs);
        let heads = self.heads.entry(owner.map(str::to_string));
        heads.or_default().merge(&names.heads);
    }

    /// The pair of sets a reference from `owner` lands in.
    /// Operation: one branch over the owner, no own calls.
    fn bucket(&mut self, owner: Option<&str>) -> &mut ContextRefs {
        match owner {
            Some(name) => self.owners.entry(name.to_string()).or_default(),
            None => &mut self.roots,
        }
    }

    /// Bring every implied name into every bucket, so a body that says `U`
    /// counts as naming the `T` that `use T as U` stands for, and one that says
    /// `Circle` as naming the `Shape` it is a variant of — in that body's own
    /// context, and only from the names it uses unqualified.
    /// Operation: iteration, own calls hidden in the closure.
    pub(crate) fn widen(&mut self) {
        let implied = self.implied.by_alias();
        let none = ContextRefs::default();
        let heads_of = |owner: Option<&str>| self.heads.get(&owner.map(str::to_string));
        self.roots
            .widen_by_implications(heads_of(None).unwrap_or(&none), &implied);
        self.owners.iter_mut().for_each(|(owner, refs)| {
            refs.widen_by_implications(heads_of(Some(owner)).unwrap_or(&none), &implied)
        });
    }

    /// Every name the graph holds, ignoring who referred to it — except a
    /// declaration naming itself, which is nobody using it.
    ///
    /// The question "does production mention this name at all" — which is what
    /// verifying a `qual:api` marker asks — is not the reachability question,
    /// and answering it from the graph keeps one collection pass serving both.
    /// The self-edge has to go, or a `qual:api` on a self-referential type
    /// would read as spent: the marker is doing its job precisely because
    /// nothing *else* names the type.
    /// Operation: two filtered merges, own calls hidden in the closure.
    pub(crate) fn flatten(&self) -> ContextRefs {
        let mut all = self.roots.clone();
        self.owners.iter().for_each(|(owner, refs)| {
            let other = |set: &HashSet<String>| -> Vec<String> {
                set.iter().filter(|n| *n != owner).cloned().collect()
            };
            all.production.extend(other(&refs.production));
            all.tests.extend(other(&refs.tests));
        });
        all
    }
}

/// Mark everything the roots reach, in the context they reach it in.
///
/// Two kinds of owner hand their references on without having to be reached
/// themselves, and both do so by contributing their *edges*, not their own name
/// — a declaration that is excused from a finding is not thereby alive.
///
/// `candidates` are the declarations under judgement; an owner outside that set
/// is one of them. `impl Ext for Vec<u8>` attributes its body to a name this
/// check never decides, so nothing could mark it live and everything the impl
/// names would read as dead. Assuming such an owner alive costs a missed
/// finding; the other direction costs a wrong one.
///
/// `excused` are the declarations whose own liveness is not in question:
/// `#[allow(dead_code)]`, `// qual:api`, a leading `_`, and `// qual:test_helper`.
/// What they name has a real user, so it must not be reported — the same reason
/// DRY-002 counts a `qual:test_helper` function's calls as production calls.
/// Operation: worklist over the graph, own calls hidden in the closures.
pub(crate) fn resolve(
    graph: &ReferenceGraph,
    candidates: &HashSet<String>,
    excused: &HashSet<String>,
) -> ContextRefs {
    let follow = |name: &str, in_test: bool| followed(graph, name, in_test);
    let seeded = |name: &String| !candidates.contains(name) || excused.contains(name);
    let mut queue: Vec<(&str, bool)> = graph
        .roots
        .production
        .iter()
        .map(|n| (n.as_str(), false))
        .chain(graph.roots.tests.iter().map(|n| (n.as_str(), true)))
        .chain(
            graph
                .owners
                .keys()
                .filter(|n| seeded(n))
                .flat_map(|n| follow(n, false)),
        )
        .collect();
    let mut alive = ContextRefs::default();
    while let Some((name, in_test)) = queue.pop() {
        if !alive.set(in_test).insert(name.to_string()) {
            continue;
        }
        queue.extend(follow(name, in_test));
    }
    alive
}

/// What a declaration that is alive in `in_test` context keeps alive in turn.
/// A test-only declaration hands *all* of its references on as test references:
/// its production ones are only compiled because it is, and it is only there for
/// the tests.
/// Operation: map lookup + two mapped iterators, no own calls.
fn followed<'a>(graph: &'a ReferenceGraph, name: &str, in_test: bool) -> Vec<(&'a str, bool)> {
    graph
        .owners
        .get(name)
        .into_iter()
        .flat_map(|refs| {
            refs.production
                .iter()
                .map(move |n| (n.as_str(), in_test))
                .chain(refs.tests.iter().map(|n| (n.as_str(), true)))
        })
        .collect()
}

/// Who names whom in production, both ways, among some names.
struct Edges<'a> {
    from: HashMap<&'a str, Vec<&'a str>>,
    to: HashMap<&'a str, Vec<&'a str>>,
}

impl<'a> Edges<'a> {
    /// The edges among `names`; of those in `of_tests`, the uses of test
    /// code count too.
    /// Operation: one insert each way per edge, no own calls.
    fn among(
        graph: &'a ReferenceGraph,
        names: &HashSet<&'a str>,
        of_tests: &HashSet<String>,
    ) -> Self {
        let mut edges = Self {
            from: HashMap::new(),
            to: HashMap::new(),
        };
        for user in names {
            let with_tests = of_tests.contains(*user);
            let uses = graph.owners.get(*user).into_iter();
            let sets = uses.flat_map(|refs| {
                let tests = with_tests.then_some(&refs.tests);
                std::iter::once(&refs.production).chain(tests)
            });
            let named = sets.flatten().map(String::as_str);
            for used in named.filter(|name| names.contains(name)) {
                edges.from.entry(user).or_default().push(used);
                edges.to.entry(used).or_default().push(user);
            }
        }
        edges
    }
}

/// What `next` leads to from `start` beyond what was `seen` before; `start` is
/// among it if a way leads back.
/// Operation: worklist, no own calls.
fn led_to<'a>(
    start: &'a str,
    next: &HashMap<&'a str, Vec<&'a str>>,
    seen: &mut HashSet<&'a str>,
) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut open = vec![start];
    while let Some(name) = open.pop() {
        for name in next.get(name).into_iter().flatten() {
            if seen.insert(name) {
                found.insert(name.to_string());
                open.push(name);
            }
        }
    }
    found
}

/// Names that together lead to all others, none of them to another: going
/// through `names`, whatever no earlier one led to, and of those going back
/// whatever no later one leads to.
/// Operation: two passes, own call in the closure.
fn ways_in<'a>(mut names: Vec<&'a str>, next: &HashMap<&'a str, Vec<&'a str>>) -> Vec<&'a str> {
    for _pass in ["forth", "back"] {
        let mut seen = HashSet::new();
        let mut starts_anew = |name: &&'a str| {
            let is_new = seen.insert(*name);
            if is_new {
                led_to(name, next, &mut seen);
            }
            is_new
        };
        names.retain(|name| starts_anew(name));
        names.reverse();
    }
    names
}

/// The rings among the `candidates`: names that lead to each other and that
/// nothing else leads to, not the roots and no other ring either. A name such a
/// ring merely uses is in none. Each name is visited a fixed number of times,
/// however long the chains between them are.
/// Operation: selection of the unreached, own calls in closures.
pub(crate) fn rings(graph: &ReferenceGraph, candidates: &HashSet<String>) -> Vec<HashSet<String>> {
    rings_with(graph, candidates, &HashSet::new())
}

/// The rings among the `candidates`, where of those in `of_tests` what test
/// code uses counts as well, and a test reaching one reaches it: a helper of
/// `[tests] helper_paths` is there for the tests.
/// Operation: selection of the unreached, own calls in closures.
pub(crate) fn rings_with(
    graph: &ReferenceGraph,
    candidates: &HashSet<String>,
    of_tests: &HashSet<String>,
) -> Vec<HashSet<String>> {
    let resolved = || resolve(graph, candidates, &HashSet::new());
    let alive = resolved();
    let reached = |name: &&String| {
        alive.production.contains(*name) || of_tests.contains(*name) && alive.tests.contains(*name)
    };
    let names = candidates.iter().filter(|name| !reached(name));
    let unreached: HashSet<&str> = names.map(String::as_str).collect();
    let edges = || Edges::among(graph, &unreached, of_tests);
    let edges = edges();
    let ways_in = || ways_in(unreached.iter().copied().collect(), &edges.from);
    // Whatever leads to a way in, it leads to as well, or it were none.
    let ring = |name| led_to(name, &edges.to, &mut HashSet::new());
    let rings = ways_in().into_iter().map(ring);
    rings.filter(|ring| !ring.is_empty()).collect()
}
