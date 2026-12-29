use std::collections::HashSet;

use syn::visit::Visit;

use super::allow_scope::{is_export_root, AllowScope, DeadCodeLevel};
use super::call_rings::CallRings;
use super::inherited_allow::InheritedLevels;
use super::resolved::{Resolved, Verdict};
use super::split_names::ContextRefs;
use super::usage::Usage;
use super::{has_cfg_test, has_test_attr, is_test_scope, qualify_name};
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::file_visitor::FileVisitor;
use crate::adapters::shared::item_shape::{impl_item_attrs, item_attrs, trait_item_attrs};

// ── DeclaredFnCollector (for dead code) ─────────────────────────

/// AST visitor that collects all declared function/method names with metadata.
pub(crate) struct DeclaredFnCollector {
    pub(crate) file: String,
    pub(crate) functions: Vec<DeclaredFunction>,
    in_test: bool,
    parent_type: Option<String>,
    is_trait_impl: bool,
    /// In an `impl` block whose attribute exports its methods.
    exported: bool,
    allow: AllowScope,
    /// The `dead_code` level each file arrives with, from the module that
    /// declares it — a lint level does not stop at a file boundary.
    inherited: InheritedLevels,
}

impl DeclaredFnCollector {
    pub(crate) fn new(inherited: InheritedLevels) -> Self {
        Self {
            file: String::new(),
            functions: Vec::new(),
            in_test: false,
            parent_type: None,
            is_trait_impl: false,
            exported: false,
            allow: AllowScope::default(),
            inherited,
        }
    }
}

impl FileVisitor for DeclaredFnCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.in_test = false;
        let inherited = self
            .inherited
            .get(file_path)
            .copied()
            .unwrap_or(DeadCodeLevel::Report);
        self.allow = AllowScope::with_baseline(inherited);
        self.parent_type = None;
        self.is_trait_impl = false;
    }
}

impl<'ast> Visit<'ast> for DeclaredFnCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let name = node.sig.ident.to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            is_main: name == "main",
            is_test: self.in_test || has_test_attr(&node.attrs) || has_cfg_test(&node.attrs),
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self.allow.covers(&node.attrs),
            name,
            file: self.file.clone(),
            line: start.line,
            column: start.column,
            ..Default::default()
        });
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let prev_parent = self.parent_type.take();
        let prev_is_trait = self.is_trait_impl;
        let is_export = || is_export_root(&node.attrs);
        let prev_exported = std::mem::replace(&mut self.exported, is_export());

        self.is_trait_impl = node.trait_.is_some();
        if let syn::Type::Path(tp) = &*node.self_ty {
            if let Some(seg) = tp.path.segments.last() {
                self.parent_type = Some(seg.ident.to_string());
            }
        }

        syn::visit::visit_item_impl(self, node);

        self.parent_type = prev_parent;
        self.is_trait_impl = prev_is_trait;
        self.exported = prev_exported;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let name = node.sig.ident.to_string();
        let start = node.sig.ident.span().start();
        self.functions.push(DeclaredFunction {
            qualified_name: qualify_name(&self.parent_type, &name),
            is_test: self.in_test || has_test_attr(&node.attrs) || has_cfg_test(&node.attrs),
            is_trait_impl: self.is_trait_impl,
            is_method: true,
            is_pub: matches!(node.vis, syn::Visibility::Public(_)),
            dead_code_exempt: self.allow.covers(&node.attrs) || self.exported,
            name,
            file: self.file.clone(),
            line: start.line,
            column: start.column,
            ..Default::default()
        });
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            let name = node.sig.ident.to_string();
            let start = node.sig.ident.span().start();
            self.functions.push(DeclaredFunction {
                qualified_name: qualify_name(&self.parent_type, &name),
                is_test: self.in_test,
                is_trait_impl: true,
                is_method: true,
                is_pub: true,
                dead_code_exempt: false,
                name,
                file: self.file.clone(),
                line: start.line,
                column: start.column,
                ..Default::default()
            });
        }
    }

    fn visit_file(&mut self, node: &'ast syn::File) {
        self.allow.enter_file(&node.attrs);
        syn::visit::visit_file(self, node);
    }

    /// Every item goes through here, so the two scope-forming attributes are
    /// handled once instead of on the handful of shapes that happen to need an
    /// override: `#[cfg(test)]` on a const or a `use` scopes exactly as it does
    /// on a function, and a lint level set on an `impl` or a function covers
    /// what is declared inside it.
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let attrs = item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        let is_fn = matches!(node, syn::Item::Fn(_));
        self.in_test = prev_in_test || is_test_scope(attrs, is_fn);
        syn::visit::visit_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }

    /// Associated items do not pass through `visit_item`, so the same scoping
    /// happens at their own dispatch — a `#[cfg(test)]` associated const or
    /// type carries references just as a free one does.
    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let attrs = impl_item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        let is_fn = matches!(node, syn::ImplItem::Fn(_));
        self.in_test = prev_in_test || is_test_scope(attrs, is_fn);
        syn::visit::visit_impl_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let attrs = trait_item_attrs(node);
        let prev_in_test = self.in_test;
        let prev_allow = self.allow.enter(attrs);
        self.in_test = prev_in_test || has_cfg_test(attrs);
        syn::visit::visit_trait_item(self, node);
        self.allow.leave(prev_allow);
        self.in_test = prev_in_test;
    }
}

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
    // A test helper has its user in the tests, if one of them names it.
    let serves = |d: &DeclaredFunction| d.is_test_helper && used.tests.contains(&d.name);
    let judged = |d: &DeclaredFunction| !should_exclude_uncalled(d) && !serves(d);
    let rings = CallRings::among(usage, judged);
    rings.take_out_of(&mut used);
    let resolved = usage.resolved();
    let callers = Callers {
        used,
        rings,
        resolved,
    };
    let uncalled = find_uncalled(declared, &callers);
    let test_only = find_test_only(declared, &callers);
    merge_warnings(uncalled, test_only)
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
}

impl Callers<'_> {
    /// Whether the names leave nothing but `by` as a user.
    /// Operation: set lookups, no own calls.
    fn by_name(&self, d: &DeclaredFunction, by: Verdict) -> bool {
        let named =
            |names: &HashSet<String>| names.contains(&d.name) || names.contains(&d.qualified_name);
        let in_tests = named(&self.used.tests);
        !named(&self.used.production) && in_tests == (by == Verdict::Tests)
    }

    /// Whether nothing but `by` calls it. One in a ring has callers, as the
    /// index rightly says.
    /// Operation: verdict dispatch, own calls in closures.
    fn are_only(&self, by: Verdict, d: &DeclaredFunction) -> bool {
        let verdict = self.resolved.verdict((&d.file, d.place(), &d.name));
        let by_name = self.by_name(d, by);
        let called = verdict == Verdict::Production && !self.rings.contains(&d.name);
        !called && verdict.only(by, by_name)
    }

    /// What to add if the names show a use the index gives to something else.
    /// Operation: set lookups, no own calls.
    fn namesake_hint(&self, by: Verdict, d: &DeclaredFunction) -> &'static str {
        let named =
            |names: &HashSet<String>| names.contains(&d.name) || names.contains(&d.qualified_name);
        let in_tests = by == Verdict::Nobody && named(&self.used.tests);
        match named(&self.used.production) || in_tests {
            true => NAMESAKE,
            false => "",
        }
    }
}

/// Why a finding the index made names something that stands elsewhere.
pub(crate) const NAMESAKE: &str = " (what is used is another item of this name)";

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
/// flagging so the user sees that their annotation is stale.
/// Operation: boolean logic combining multiple exclusion criteria.
fn should_exclude_uncalled(d: &DeclaredFunction) -> bool {
    d.is_api || is_excused_unmarked(d)
}

/// The exclusions that need no marker.
/// Operation: boolean logic, no own calls.
pub(crate) fn is_excused_unmarked(d: &DeclaredFunction) -> bool {
    d.is_main || d.is_test || d.is_trait_impl || d.dead_code_exempt
}

/// Check if a declared function should be excluded from the TestOnly
/// dead-code check. `// qual:test_helper` IS in this list — silencing
/// the testonly finding is the whole point of the annotation.
/// Operation: delegates to should_exclude_uncalled + test_helper check.
fn should_exclude_test_only(d: &DeclaredFunction) -> bool {
    d.is_test_helper || should_exclude_uncalled(d)
}
