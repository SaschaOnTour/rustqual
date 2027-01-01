//! Names split by the context they were seen in.
//!
//! Two collectors answer "which names does production use, and which only
//! tests": the call graph behind DRY-002 and the reference set behind DRY-006.
//! They differ in *what* counts as a use — a call/construction position versus
//! any occurrence — but not in how the split is kept: the same two sets, the
//! same production/test switch, the same per-file driver, the same
//! `#[cfg(test)] mod` scoping. That part lives here once.

use std::collections::HashSet;

use syn::visit::Visit;

use crate::adapters::shared::use_tree::UseLeaves;

use super::call_kinds::{CallKind, ContextKinds};
use super::use_bindings::{ContextUses, Implications};

use super::{has_cfg_test, is_test_code};

/// Names seen in production code and names seen only in test code.
///
/// The pair on its own, without the walker state around it: `SplitNames` is one
/// of these plus the switch, and `liveness::ReferenceGraph` keeps one per
/// declaration. Both mean the same thing by the two sets, so they say it once.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContextRefs {
    pub(crate) production: HashSet<String>,
    pub(crate) tests: HashSet<String>,
}

impl ContextRefs {
    /// Operation: two unions, no own calls.
    pub(crate) fn merge(&mut self, other: &ContextRefs) {
        self.production.extend(other.production.iter().cloned());
        self.tests.extend(other.tests.iter().cloned());
    }

    /// The set for a given context.
    /// Operation: one branch, no own calls.
    pub(crate) fn set(&mut self, in_test: bool) -> &mut HashSet<String> {
        if in_test {
            &mut self.tests
        } else {
            &mut self.production
        }
    }
}

/// The two sets plus the switch between them.
#[derive(Clone, Default)]
pub(crate) struct SplitNames {
    pub(crate) refs: ContextRefs,
    /// The subset of `refs` used *unqualified*: a bare `perform()`, the first
    /// segment of `Form::Circle`, and — since a token stream cannot tell —
    /// every ident recovered from a macro body. Only these can consume what a
    /// `use` bound, so only these drive the implications.
    pub(crate) heads: ContextRefs,
    pub(crate) uses: ContextUses,
    /// The renames of the `use`s of blocks, which the walk resolves where
    /// they stand (`Locals::through_renames`). Kept for the readers an extra
    /// name only silences, in case a name reached a set unresolved.
    pub(crate) block_renames: ContextUses,
    /// What the calls of each name say about what it runs — see `call_kinds`.
    pub(crate) kinds: ContextKinds,
    pub(crate) in_test: bool,
}

impl SplitNames {
    /// Remember what a `use` implies, in the current context.
    /// Trivial: delegates with the current context.
    pub(crate) fn record_use(&mut self, leaves: UseLeaves) {
        self.uses.record(self.in_test, leaves);
    }

    /// The call set with every `use` implication resolved — what DRY-002
    /// reads. It is a separate value on purpose: `refs` itself stays what the
    /// code literally calls, because TQ-003 and the marker check read it with
    /// "production calls it" as their trigger, and there a name pooled in by
    /// bare grain — an unrelated rename, a same-named module — is not a
    /// missed finding but an invented one. Tests are the other way round:
    /// a test reaching a function through an alias does test it, so the test
    /// side may always be read widened.
    /// Integration: clone, widen, return.
    pub(crate) fn widened(&self) -> ContextRefs {
        let mut refs = self.refs.clone();
        refs.widen_by_implications(&self.heads, &self.all_renames().by_alias());
        refs
    }

    /// `widened` by the renames of modules and files alone: a block's rename
    /// means its original in that block only, where the walk resolved it.
    /// For a reader an extra name makes invent a finding (what tests reach).
    /// Integration: clone, widen, return.
    pub(crate) fn widened_by_modules(&self) -> ContextRefs {
        let mut refs = self.refs.clone();
        refs.widen_by_implications(&self.heads, &self.uses.renames().by_alias());
        refs
    }

    /// Every rename, of blocks too.
    /// Operation: two concatenations, no own calls.
    pub(crate) fn all_renames(&self) -> Implications {
        let (mut all, blocks) = (self.uses.renames(), self.block_renames.renames());
        all.production.extend(blocks.production);
        all.tests.extend(blocks.tests);
        all
    }

    /// Add what another walk over the same files found.
    /// Operation: set unions, no own calls.
    pub(crate) fn absorb(&mut self, other: SplitNames) {
        self.refs.production.extend(other.refs.production);
        self.refs.tests.extend(other.refs.tests);
        self.heads.production.extend(other.heads.production);
        self.heads.tests.extend(other.heads.tests);
        self.uses.production.extend(other.uses.production);
        self.uses.tests.extend(other.uses.tests);
        let blocks = other.block_renames;
        self.block_renames.production.extend(blocks.production);
        self.block_renames.tests.extend(blocks.tests);
        self.kinds.absorb(&other.kinds);
    }

    /// Note what one use of `name` says about what it runs.
    /// Trivial: delegates with the current context.
    pub(crate) fn note_kind(&mut self, name: &str, kind: CallKind) {
        self.kinds.note(self.in_test, name, kind);
    }

    /// Record a name that is both a reference and a head.
    /// Operation: two inserts, no own calls.
    pub(crate) fn record_head(&mut self, name: String) {
        self.note_kind(&name, CallKind::Either);
        self.heads.set(self.in_test).insert(name.clone());
        self.refs.set(self.in_test).insert(name);
    }

    /// The set for the current context.
    /// Trivial: delegates to the pair.
    pub(crate) fn target(&mut self) -> &mut HashSet<String> {
        self.refs.set(self.in_test)
    }

    /// Enter a node that may be test-only, returning the context to restore
    /// afterwards. The switch has to happen on every attributed node: a
    /// reference from a `#[cfg(test)]` one that lands in the production set
    /// means a test-only declaration produces no finding at all.
    ///
    /// Test context is sticky: an item inside an already test-only scope stays
    /// test-only whatever its own attributes say.
    /// Operation: attribute checks + flag update, no own calls.
    pub(crate) fn enter(&mut self, attrs: &[syn::Attribute]) -> bool {
        let previous = self.in_test;
        self.in_test = previous || has_cfg_test(attrs);
        previous
    }

    /// Enter an item.
    /// Trivial: one flag.
    pub(crate) fn enter_item(&mut self, attrs: &[syn::Attribute], is_fn: bool) -> bool {
        let previous = self.in_test;
        self.in_test = previous || is_test_code(attrs, is_fn);
        previous
    }

    /// Operation: flag restore, no own calls.
    pub(crate) fn leave(&mut self, previous: bool) {
        self.in_test = previous;
    }
}

/// A visitor that keeps its names split by context.
pub(crate) trait SplitCollector {
    fn names(&mut self) -> &mut SplitNames;

    /// The walk enters the file at `path`.
    /// Trivial: nothing to do unless a collector cares.
    fn enter_file(&mut self, _path: &str) {}
}

/// The `Visit` methods that switch test context, one per node kind that can
/// carry `#[cfg(test)]`.
///
/// This exists as a list rather than as hand-written methods because the gap it
/// closes is always the same shape — *a node kind nobody thought of*. Three
/// review rounds found three of them (associated items, then fields, variants
/// and foreign items), each time in only one of the two collectors. Adding a
/// kind here fixes both at once, and the list itself is the documentation of
/// what is covered.
///
/// Body nodes are in the list too. An earlier version left them out on the
/// grounds that "the enclosing item already decided", which confused *the item
/// is production* with *everything in it is production* — precisely what `cfg`
/// does not mean. A `#[cfg(test)] let` is absent from a non-test build, so what
/// it names is a test reference.
///
/// The list is derived rather than guessed: `syn` has sixty-nine structs with
/// an `attrs` field, and they reach a visitor through the dispatches named here
/// (`Item`, `ImplItem`, `TraitItem`, `ForeignItem`, `Stmt`, `Expr`, `Pat`,
/// `GenericParam`) or as their own node (`Field`, `Variant`, `Arm`,
/// `FieldValue`, `FieldPat`, `BareFnArg`, `Receiver`, `Variadic`,
/// `BareVariadic`). That is all of them.
///
/// The signature and generic positions were once left out on the theory that an
/// attribute there cannot remove a reference. It can: `fn(#[cfg(test)] Fixture)`
/// and `struct Holder<#[cfg(test)] T = Fixture>` both compile, and both drop the
/// only mention of `Fixture` outside a test build. Checking what the compiler
/// accepts beats reasoning about it.
///
/// `File` is the one attributed node handled elsewhere — its inner attributes
/// are what the whole-file test classification reads, one level up.
macro_rules! test_scoped_visits {
    () => {
        fn visit_item(&mut self, node: &'ast syn::Item) {
            let attrs = crate::adapters::shared::item_shape::item_attrs(node);
            let is_fn = matches!(node, syn::Item::Fn(_));
            let previous = self.names.enter_item(attrs, is_fn);
            syn::visit::visit_item(self, node);
            self.names.leave(previous);
        }

        fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
            let attrs = crate::adapters::shared::item_shape::impl_item_attrs(node);
            let is_fn = matches!(node, syn::ImplItem::Fn(_));
            let previous = self.names.enter_item(attrs, is_fn);
            syn::visit::visit_impl_item(self, node);
            self.names.leave(previous);
        }

        fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
            let previous = self
                .names
                .enter(crate::adapters::shared::item_shape::trait_item_attrs(node));
            syn::visit::visit_trait_item(self, node);
            self.names.leave(previous);
        }

        fn visit_foreign_item(&mut self, node: &'ast syn::ForeignItem) {
            let previous =
                self.names
                    .enter(crate::adapters::shared::item_shape::foreign_item_attrs(
                        node,
                    ));
            syn::visit::visit_foreign_item(self, node);
            self.names.leave(previous);
        }

        fn visit_field(&mut self, node: &'ast syn::Field) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_field(self, node);
            self.names.leave(previous);
        }

        fn visit_variant(&mut self, node: &'ast syn::Variant) {
            let previous = self.names.enter(&node.attrs);
            crate::adapters::analyzers::dry::split_names::walk_variant_members(self, node);
            self.names.leave(previous);
        }

        fn visit_stmt(&mut self, node: &'ast syn::Stmt) {
            let previous = self
                .names
                .enter(crate::adapters::shared::item_shape::stmt_attrs(node));
            syn::visit::visit_stmt(self, node);
            self.names.leave(previous);
        }

        fn visit_arm(&mut self, node: &'ast syn::Arm) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_arm(self, node);
            self.names.leave(previous);
        }

        fn visit_expr(&mut self, node: &'ast syn::Expr) {
            let previous = self
                .names
                .enter(crate::adapters::shared::item_shape::expr_attrs(node));
            syn::visit::visit_expr(self, node);
            self.names.leave(previous);
        }

        fn visit_pat(&mut self, node: &'ast syn::Pat) {
            let previous = self
                .names
                .enter(crate::adapters::shared::item_shape::pat_attrs(node));
            syn::visit::visit_pat(self, node);
            self.names.leave(previous);
        }

        fn visit_field_value(&mut self, node: &'ast syn::FieldValue) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_field_value(self, node);
            self.names.leave(previous);
        }

        /// A parameter (`fn f(#[cfg(test)] x: T)`) carries its attributes here.
        fn visit_pat_type(&mut self, node: &'ast syn::PatType) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_pat_type(self, node);
            self.names.leave(previous);
        }

        fn visit_field_pat(&mut self, node: &'ast syn::FieldPat) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_field_pat(self, node);
            self.names.leave(previous);
        }

        fn visit_generic_param(&mut self, node: &'ast syn::GenericParam) {
            let previous =
                self.names
                    .enter(crate::adapters::shared::item_shape::generic_param_attrs(
                        node,
                    ));
            syn::visit::visit_generic_param(self, node);
            self.names.leave(previous);
        }

        fn visit_bare_fn_arg(&mut self, node: &'ast syn::BareFnArg) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_bare_fn_arg(self, node);
            self.names.leave(previous);
        }

        fn visit_receiver(&mut self, node: &'ast syn::Receiver) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_receiver(self, node);
            self.names.leave(previous);
        }

        fn visit_variadic(&mut self, node: &'ast syn::Variadic) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_variadic(self, node);
            self.names.leave(previous);
        }

        fn visit_bare_variadic(&mut self, node: &'ast syn::BareVariadic) {
            let previous = self.names.enter(&node.attrs);
            syn::visit::visit_bare_variadic(self, node);
            self.names.leave(previous);
        }
    };
}

pub(crate) use test_scoped_visits;

/// Run `collector` over every file with the context set from `cfg_test_files`,
/// and hand back `(production, tests)`.
/// Operation: per-file context switch + visitor run, own calls in the closure.
pub(crate) fn collect_split<V>(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
    collector: &mut V,
) -> SplitNames
where
    V: SplitCollector + for<'ast> Visit<'ast>,
{
    parsed.iter().for_each(|(path, _, file)| {
        collector.names().in_test = cfg_test_files.contains(path);
        collector.enter_file(path);
        // Through the trait, not `syn::visit::visit_file` — same reason as
        // `file_visitor::visit_all_files`: a collector that overrides
        // `visit_file` to read a file's inner attributes must actually see it.
        collector.visit_file(file);
    });
    std::mem::take(collector.names())
}

/// Everything of a variant except its name: attributes, fields, discriminant.
///
/// The name is a declaration, not a reference — the same rule as for the enum
/// itself. Recording it put `Other` into the bucket of every enum declaring an
/// `Other`, and once a variant implies its enum (`use Shape::*`), one enum's
/// declaration vouched for another enum nothing used.
/// Operation: three walks, no own calls.
pub(crate) fn walk_variant_members<'ast, V: Visit<'ast> + ?Sized>(
    visitor: &mut V,
    node: &'ast syn::Variant,
) {
    node.attrs.iter().for_each(|a| visitor.visit_attribute(a));
    visitor.visit_fields(&node.fields);
    if let Some((_, discriminant)) = &node.discriminant {
        visitor.visit_expr(discriminant);
    }
}
