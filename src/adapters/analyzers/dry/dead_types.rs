//! DRY-006: types and constants nothing refers to.
//!
//! The counterpart of DRY-002 for everything that is not a function. Both use
//! the same shape — declarations on one side, a workspace-wide reference set on
//! the other — and the same exemptions, so an author does not have to learn two
//! rules: `#[allow(dead_code)]`, `// qual:api` and `// qual:test_helper` mean
//! here exactly what they mean there.
//!
//! What a declaration refers to is not the same as what keeps it alive: two
//! types naming each other mention both names while nothing reaches either. The
//! verdict therefore comes from `liveness` — a walk from the roots — and this
//! module supplies its seeds.

use std::collections::HashSet;

use super::dead_code::namesake;
use super::liveness::{self, ReferenceGraph};
use super::resolved::{Resolved, Verdict};
use super::split_names::ContextRefs;
use super::type_references::UsedTypes;
use super::usage::Usage;
use crate::adapters::shared::declared_type::{DeclaredType, TypeItemKind};

/// Why a declaration is dead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeadTypeKind {
    /// Nothing anywhere refers to it.
    Unused,
    /// Only test code refers to it.
    TestOnly,
}

/// A warning about a declaration nothing (or only test code) refers to.
#[derive(Debug, Clone)]
pub struct DeadTypeWarning {
    pub name: String,
    /// What was declared — `struct`, `const`, … — so the message can say so.
    pub item: TypeItemKind,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name, in characters.
    pub column: usize,
    pub kind: DeadTypeKind,
    pub suggestion: String,
    /// What to check first, also part of `suggestion`. Empty if nothing.
    pub hint: &'static str,
}

/// Detect dead types and constants across the workspace.
/// Integration: the walk from the roots, then the two findings.
/// Note: the `detect_dead_types` config flag is checked by the pipeline caller.
pub(crate) fn detect_dead_types(usage: &Usage<'_>) -> Vec<DeadTypeWarning> {
    let declared = usage.types();
    let graph = &usage.used_types().graph;
    let mut alive = liveness::resolve(
        graph,
        &owner_candidates(declared.iter()),
        &excused_names(declared, usage.helper_files()),
    );
    let alone = helpers_without_a_user(graph, declared);
    alive.production.retain(|name| !alone.contains(name));
    let users = Users {
        alive,
        resolved: usage.resolved(),
        helper_files: usage.helper_files(),
    };
    let mut found = find_unused(declared, &users);
    found.extend(find_test_only(declared, &users));
    found
}

/// Who refers to what: what the walk reached, and the index, where a name does
/// not tell namesakes apart.
struct Users<'a> {
    alive: ContextRefs,
    resolved: &'a Resolved,
    helper_files: &'a HashSet<String>,
}

impl Users<'_> {
    /// Whether the walk leaves nothing but `by`.
    /// Operation: set lookups, no own calls.
    fn by_name(&self, d: &DeclaredType, by: Verdict) -> bool {
        let in_tests = self.alive.tests.contains(&d.name);
        !self.alive.production.contains(&d.name) && in_tests == (by == Verdict::Tests)
    }

    /// Whether nothing but `by` refers to it, and what to add if only the index
    /// can tell.
    /// Operation: verdict dispatch, own calls in closures.
    fn are_only(&self, by: Verdict, d: &DeclaredType) -> Option<&'static str> {
        let verdict = self
            .resolved
            .verdict((&d.file, (d.line, d.column), &d.name));
        let verdict = verdict.in_helper_file(self.helper_files.contains(&d.file));
        let by_name = self.by_name(d, by);
        let in_tests = by == Verdict::Nobody && self.alive.tests.contains(&d.name);
        let is_other = self.alive.production.contains(&d.name) || in_tests;
        let hint = if is_other { namesake(by) } else { "" };
        verdict.only(by, by_name).then_some(hint)
    }
}

/// The test helpers only their own ring refers to in production. The marker speaks for what a
/// helper names, and those refer back to it, which makes it no user of itself.
/// Operation: filter over the rings, own calls in closures.
fn helpers_without_a_user(graph: &ReferenceGraph, declared: &[DeclaredType]) -> HashSet<String> {
    let judged = || owner_candidates(declared.iter().filter(|d| !excluded(d)));
    let in_rings = || -> HashSet<String> {
        let rings = liveness::rings(graph, &judged());
        rings.into_iter().flatten().collect()
    };
    let helpers = declared.iter().filter(|d| d.is_test_helper);
    let helpers: HashSet<&String> = helpers.map(|d| &d.name).collect();
    if helpers.is_empty() {
        return HashSet::new();
    }
    let mut alone = in_rings();
    alone.retain(|name| helpers.contains(name));
    alone
}

/// What production refers to, for a marker to be judged by: not a type only
/// its own ring refers to, which the marker alone keeps from a finding. A
/// mention from a declaration that is dead itself counts all the same.
/// Operation: filter over the names, own calls in closures.
pub(crate) fn refs_beyond_rings(used: &UsedTypes, declared: &[DeclaredType]) -> HashSet<String> {
    let unmarked = |d: &&DeclaredType| !excused_unmarked(d);
    let candidates = || owner_candidates(declared.iter().filter(unmarked));
    let in_rings = || -> HashSet<String> {
        let rings = liveness::rings(&used.graph, &candidates());
        rings.into_iter().flatten().collect()
    };
    used.mentioned.difference(&in_rings()).cloned().collect()
}

/// Every declaration that can own references. What the graph attributes to
/// anything else — a foreign type an extension trait is implemented for, a
/// blanket impl's type parameter — is rooted instead, since no verdict can ever
/// reach it.
///
/// A **type alias is not an owner**: `impl Alias { … }` attaches its items to
/// the aliased type, so whether the alias itself is used says nothing about
/// them, and answering the one question with the other reported what those
/// methods name as dead. The alias is still judged as a declaration; only its
/// role as an owner is dropped, which costs one thing — a type named solely by
/// an unused alias stays alive.
/// Operation: filter + collect, own calls hidden in the closures.
fn owner_candidates<'a>(declared: impl Iterator<Item = &'a DeclaredType>) -> HashSet<String> {
    declared
        .filter(|d| d.kind != TypeItemKind::TypeAlias)
        .map(|d| d.name.clone())
        .collect()
}

/// Declarations whose own liveness is not in question, so what they name has a
/// real user: `#[allow(dead_code)] struct Kept { n: Named }` is a reason for
/// `Named` to exist, and reporting it would send the author to delete a field's
/// type. `// qual:test_helper` is in the list even though it does not excuse
/// `unused` — the marker says the tests are its users, and marking a fixture
/// must not then send the author to annotate every type the fixture names, one
/// by one. They contribute their references, not their own name: being excused
/// from a finding is not the same as being alive. A type of a helper file
/// (`[tests] helper_paths`) is not among them: what it names counts for the
/// tests already, and only a user of its own makes it one (else `struct Cell
/// { next: Option<Box<Cell>> }` there keeps itself alive).
/// Operation: filter + collect, own calls hidden in the closures.
fn excused_names(declared: &[DeclaredType], helper_files: &HashSet<String>) -> HashSet<String> {
    let marked = |d: &DeclaredType| d.is_test_helper && !helper_files.contains(&d.file);
    declared
        .iter()
        .filter(|d| excluded(d) || marked(d))
        .map(|d| d.name.clone())
        .collect()
}

/// Declarations nothing refers to, from production or test code.
/// `// qual:test_helper` does NOT exclude here — a helper nothing refers to is
/// dead whatever the marker claims, mirroring DRY-002.
/// Trivial: delegates with the words of this finding.
fn find_unused(declared: &[DeclaredType], users: &Users<'_>) -> Vec<DeadTypeWarning> {
    warnings_where(declared, DeadTypeKind::Unused, |d| {
        let hint = users.are_only(Verdict::Nobody, d)?;
        Some((format!("never used{hint}; consider removing"), hint))
    })
}

/// Declarations only test code refers to. Never one in test code, which is
/// what tests are for.
/// Operation: one condition, own calls in the closure.
fn find_test_only(declared: &[DeclaredType], users: &Users<'_>) -> Vec<DeadTypeWarning> {
    warnings_where(declared, DeadTypeKind::TestOnly, |d| {
        let hint = users.are_only(Verdict::Tests, d)?;
        (!d.is_test_helper && !d.is_test).then(|| {
            let advice = format!(
                "only used from test code (a doc example counts){hint}; annotate with \
                 // qual:api if it is public API, // qual:test_helper if it serves \
                 the tests, or move it to the tests"
            );
            (advice, hint)
        })
    })
}

/// One warning per declaration that is not exempt and that `advice` has
/// something to say about.
/// Operation: filtering, own calls hidden in the closures.
fn warnings_where(
    declared: &[DeclaredType],
    kind: DeadTypeKind,
    advice: impl Fn(&DeclaredType) -> Option<(String, &'static str)>,
) -> Vec<DeadTypeWarning> {
    let judged = declared.iter().filter(|d| !excluded(d));
    judged
        .filter_map(|d| Some(warning(d, kind, advice(d)?)))
        .collect()
}

/// Exemptions shared by both findings. A leading underscore is the language's
/// own "deliberately unused" convention — rustc's `dead_code` lint honours it,
/// and a check that argued with the compiler here would just be noise.
/// `// qual:api` excuses nothing in test code, which no consumer outside can
/// name: a type there is judged like one in production.
/// Operation: boolean combination, no own calls.
fn excluded(d: &DeclaredType) -> bool {
    (d.is_api && !d.is_test) || excused_unmarked(d)
}

/// The exemptions that need no marker.
/// Operation: boolean combination, no own calls.
fn excused_unmarked(d: &DeclaredType) -> bool {
    d.dead_code_exempt || d.name.starts_with('_')
}

/// Build one warning, naming the kind of declaration it is about.
/// Operation: struct construction, no own calls.
fn warning(
    d: &DeclaredType,
    kind: DeadTypeKind,
    (advice, hint): (String, &'static str),
) -> DeadTypeWarning {
    DeadTypeWarning {
        name: d.name.clone(),
        item: d.kind,
        file: d.file.clone(),
        line: d.line,
        column: d.column,
        kind,
        suggestion: format!("{} `{}` is {advice}", d.kind.label(), d.name),
        hint,
    }
}
