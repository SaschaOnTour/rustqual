use std::collections::HashSet;

use super::call_rings::CallRings;
use super::resolved::{Resolved, Verdict};
use super::split_names::ContextRefs;
use super::usage::Usage;
use crate::adapters::shared::declared_function::DeclaredFunction;

// ── Result types ────────────────────────────────────────────────

/// A warning about a potentially dead (unused) function.
#[derive(Debug, Clone)]
pub struct DeadCodeWarning {
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name: with file and line its identity.
    pub column: usize,
    pub kind: DeadCodeKind,
    pub suggestion: String,
    /// What to check first, also part of `suggestion`. Empty if nothing.
    pub hint: &'static str,
}

/// Classification of dead code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeadCodeKind {
    /// Function is never called from anywhere (production or test).
    Uncalled,
    /// Function is only called from `#[cfg(test)]` code, not production.
    TestOnly,
}

// ── Detection API ───────────────────────────────────────────────

/// Detect dead code across the workspace.
/// Integration: orchestrates ring search and finding.
/// Note: the `detect_dead_code` config flag is checked by the pipeline caller.
pub(crate) fn detect_dead_code(usage: &Usage<'_>) -> Vec<DeadCodeWarning> {
    let declared = usage.functions();
    // A re-export is exposure, not consumption — it does not keep a function
    // alive; what a `use` implies once its binding is consumed is in here.
    // See `call_targets::visit_item_use`.
    let mut used = usage.used_functions().any.clone();
    // A test helper has its user in the tests, if one of them names it; one
    // of a helper file only if a test reaches it, which the rings decide.
    let in_helper_file = |d: &DeclaredFunction| usage.helper_files().contains(&d.file);
    let serves = |d: &DeclaredFunction| {
        d.is_test_helper && !in_helper_file(d) && used.tests.contains(&d.name)
    };
    let judged = |d: &DeclaredFunction| !should_exclude_uncalled(d) && !serves(d);
    let rings = CallRings::among(usage, judged);
    rings.take_out_of(&mut used);
    let resolved = usage.resolved();
    let callers = Callers {
        used,
        rings,
        resolved,
        helper_files: usage.helper_files(),
    };
    let uncalled = find_uncalled(declared, &callers);
    let test_only = find_test_only(declared, &callers);
    merge_warnings(uncalled, test_only)
}

/// Whether `names` hold a use of `d`: by its name, its qualified name, or for
/// a function a block declares, its own key.
/// Operation: set lookups.
fn is_named(names: &HashSet<String>, d: &DeclaredFunction) -> bool {
    let scoped = d.scope_key.as_ref();
    names.contains(&d.name)
        || names.contains(&d.qualified_name)
        || scoped.is_some_and(|key| names.contains(key))
}

/// Merge warning lists into one.
/// Trivial: concatenation.
fn merge_warnings(
    mut uncalled: Vec<DeadCodeWarning>,
    test_only: Vec<DeadCodeWarning>,
) -> Vec<DeadCodeWarning> {
    uncalled.extend(test_only);
    uncalled
}

// ── Finding logic ───────────────────────────────────────────────

/// Who calls what: by name, and where that does not tell namesakes apart, by
/// the index.
struct Callers<'a> {
    used: ContextRefs,
    rings: CallRings,
    resolved: &'a Resolved,
    helper_files: &'a HashSet<String>,
}

impl Callers<'_> {
    /// Whether the names leave nothing but `by` as a user.
    /// Operation: set lookups, no own calls.
    fn by_name(&self, d: &DeclaredFunction, by: Verdict) -> bool {
        let named = |names: &HashSet<String>| is_named(names, d);
        let in_tests = named(&self.used.tests);
        !named(&self.used.production) && in_tests == (by == Verdict::Tests)
    }

    /// Whether nothing but `by` calls it. One in a ring has callers, as the
    /// index rightly says.
    /// Operation: verdict dispatch, own calls in closures.
    fn are_only(&self, by: Verdict, d: &DeclaredFunction) -> bool {
        let verdict = self.resolved.verdict((&d.file, d.place(), &d.name));
        let verdict = verdict.in_helper_file(self.helper_files.contains(&d.file));
        let by_name = self.by_name(d, by);
        let called = verdict == Verdict::Production && !self.rings.contains(&d.name);
        !called && verdict.only(by, by_name)
    }

    /// What to add if the names show a use the index gives to something else.
    /// Operation: set lookups, no own calls.
    fn namesake_hint(&self, by: Verdict, d: &DeclaredFunction) -> &'static str {
        let named = |names: &HashSet<String>| is_named(names, d);
        let in_tests = by == Verdict::Nobody && named(&self.used.tests);
        match named(&self.used.production) || in_tests {
            true => namesake(by),
            false => "",
        }
    }
}

/// Why the index reports what the names call used: the name stands
/// somewhere, as another item's, or in the item's own body (a recursion);
/// for a test-only finding, in production.
/// Operation: lookup.
pub(crate) fn namesake(by: Verdict) -> &'static str {
    match by {
        Verdict::Tests => {
            " (its name is in use in production, but the index finds no production use of this item)"
        }
        _ => " (its name is in use, but the index finds no use of this item outside itself)",
    }
}

/// Find functions that are never called from anywhere.
/// `// qual:test_helper` does NOT exclude here — a helper marker on a
/// function with no callers at all is still worth flagging (the
/// marker is likely stale). `// qual:api` does exclude because
/// public-API functions legitimately have no in-crate callers.
/// Operation: filtering, own calls in closures.
fn find_uncalled(declared: &[DeclaredFunction], callers: &Callers<'_>) -> Vec<DeadCodeWarning> {
    let rings = &callers.rings;
    let is_api = |d: &DeclaredFunction| rings.may_have_a_caller_outside(&d.name);
    let in_ring = |d: &DeclaredFunction| rings.contains(&d.name);
    let hint = |d: &DeclaredFunction| match in_ring(d) {
        true => "",
        false => callers.namesake_hint(Verdict::Nobody, d),
    };
    let advice = |d: &DeclaredFunction| match (in_ring(d), is_api(d)) {
        (true, true) => concat!(
            "only called by itself or by functions nothing else calls; consider ",
            "removing, or annotate with // qual:api (public API)"
        )
        .to_string(),
        (true, _) => "only called by itself or by functions nothing else calls; consider removing"
            .to_string(),
        (false, _) => format!("never called{}; consider removing", hint(d)),
    };
    let is_dead =
        |d: &DeclaredFunction| !should_exclude_uncalled(d) && callers.are_only(Verdict::Nobody, d);
    warnings_where(declared, DeadCodeKind::Uncalled, |d| {
        is_dead(d).then(|| (advice(d), hint(d)))
    })
}

/// Find functions that are only called from test code.
/// `// qual:test_helper` excludes here (narrow purpose of the marker).
/// Operation: filtering, own calls in closures.
fn find_test_only(declared: &[DeclaredFunction], callers: &Callers<'_>) -> Vec<DeadCodeWarning> {
    let rings = &callers.rings;
    let who = |d: &DeclaredFunction| match rings.contains(&d.name) {
        true => "only called from test code, and by itself or by functions only that code reaches",
        false => "only called from test code (a doc example counts)",
    };
    let advice = |d: &DeclaredFunction| {
        let hint = callers.namesake_hint(Verdict::Tests, d);
        let marker = rings.api_marker_for(&d.name);
        let advice = format!(
            "{}{hint}; move to tests/ or annotate with {marker}// qual:test_helper (test-only helper)",
            who(d)
        );
        (advice, hint)
    };
    let is_dead =
        |d: &DeclaredFunction| !should_exclude_test_only(d) && callers.are_only(Verdict::Tests, d);
    warnings_where(declared, DeadCodeKind::TestOnly, |d| {
        is_dead(d).then(|| advice(d))
    })
}

/// One warning per function `advice` has something to say about.
/// Operation: filtering + struct construction, own call hidden in the closure.
fn warnings_where(
    declared: &[DeclaredFunction],
    kind: DeadCodeKind,
    advice: impl Fn(&DeclaredFunction) -> Option<(String, &'static str)>,
) -> Vec<DeadCodeWarning> {
    let warning = |d: &DeclaredFunction| {
        let (suggestion, hint) = advice(d)?;
        Some(DeadCodeWarning {
            qualified_name: d.qualified_name.clone(),
            file: d.file.clone(),
            line: d.line,
            column: d.column,
            suggestion,
            hint,
            kind: kind.clone(),
        })
    };
    declared.iter().filter_map(warning).collect()
}

/// Check if a declared function should be excluded from the Uncalled
/// dead-code check. `// qual:test_helper` is NOT in this list — a
/// helper marker on a function with no callers at all is still worth
/// flagging so the user sees that their annotation is stale. `// qual:api`
/// excuses nothing in test code, which no consumer outside can call.
/// Operation: boolean logic combining multiple exclusion criteria.
fn should_exclude_uncalled(d: &DeclaredFunction) -> bool {
    (d.is_api && !d.is_test) || is_excused_unmarked(d)
}

/// Whether a function is excused whatever its markers say: `main`, a root of
/// the test build (a test entry point, or test code an attribute macro may
/// call; a test in some build, which the harness runs, in production code
/// too), a trait-impl method, an `#[allow(dead_code)]` or an export, or a
/// name with a leading `_` (rustc's "deliberately unused"). Any other
/// function in test code is judged like production code.
/// Operation: boolean logic, no own calls.
pub(crate) fn is_excused_unmarked(d: &DeclaredFunction) -> bool {
    d.is_main
        || (d.is_test && d.is_test_entry)
        || d.runs_as_test
        || d.is_trait_impl
        || d.dead_code_exempt
        || d.name.starts_with('_')
}

/// Check if a declared function should be excluded from the TestOnly
/// check: test code (its callers are tests, which is no finding there),
/// test helpers, and whatever is excused from Uncalled.
/// Operation: boolean logic, own call.
fn should_exclude_test_only(d: &DeclaredFunction) -> bool {
    d.is_test || d.is_test_helper || should_exclude_uncalled(d)
}
