//! Which set a path goes into: by what it stands for, its position, and what
//! surrounds it.

use std::collections::HashSet;

use super::call_targets::CallTargetCollector;
use super::expr_shape::bare_path;
use super::locals::Named;
use super::macro_input::Surroundings;
use super::split_names::SplitNames;
use super::use_bindings::leaf_head;
use crate::adapters::shared::macro_tokens;

/// Where in an expression a path stands.
#[derive(Clone, Copy)]
pub(super) enum Position {
    Call,
    /// An argument or a field value: whoever receives it is there to call it.
    HandedOn,
    /// Called on a receiver: no local can be meant.
    Method,
    Value,
}

/// Put a path into `names`: the last segment, the qualified `Type::method` form
/// with it, and — when a `use` can be behind that last segment — as a head (see
/// `leaf_head`) that drives the implications. The qualifier is never recorded:
/// it is a module or a type, not a function.
/// Operation: segment shape, a few inserts, own call in the operand.
fn record_expr_path(names: &mut SplitNames, modules: &HashSet<String>, path: &syn::Path) {
    let segments: Vec<_> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    let Some(last) = segments.last() else {
        return;
    };
    names.target().insert(last.clone());
    if let Some(qualifier) = segments.len().checked_sub(2).map(|i| &segments[i]) {
        names.target().insert(format!("{qualifier}::{last}"));
    }
    if let Some(head) = leaf_head(&segments, modules) {
        names.record_head(head.clone());
    }
}

impl CallTargetCollector {
    /// What a bare name stands for. Generated code does not see the locals
    /// around the quotation.
    /// Operation: exemption + lookup, own call in the closure.
    pub(super) fn named_bare(&self, name: &str) -> Named {
        let lookup = || self.locals.lookup(name, self.names.in_test);
        if self.surroundings.is_quotation() {
            Named::Function
        } else {
            lookup()
        }
    }

    /// What `path` stands for. No local is meant by a method. A path through a
    /// module of the standard library ends at a function of its own; one
    /// through a trait (`std::io::Read::read`) may run the workspace's.
    /// Operation: exemptions, own calls in closures.
    fn named(&self, path: &syn::Path, position: Position) -> Named {
        if matches!(position, Position::Method) {
            return Named::Function;
        }
        let lookup = |name: &syn::Ident| self.named_bare(&name.to_string());
        let in_std = || self.declared.leads_to_std(path);
        let through_type = || {
            let qualifier = path.segments.iter().rev().nth(1);
            qualifier.is_some_and(|name| macro_tokens::is_component_name(&name.ident))
        };
        match path.get_ident() {
            Some(name) => lookup(name),
            None if !in_std() => Named::Function,
            None if through_type() => Named::Unclear,
            None => Named::Local,
        }
    }

    /// Whether `path`, standing for a value, may name a function of the
    /// workspace.
    /// Trivial: one comparison.
    pub(super) fn may_name_function(&self, path: &syn::Path) -> bool {
        self.named(path, Position::Value) != Named::Local
    }

    /// Record a path unless it names no function of the workspace, in the set
    /// its position and surroundings call for.
    /// Operation: set choice, own calls in the operands.
    pub(super) fn record(&mut self, path: &syn::Path, position: Position) {
        let in_test = self.names.in_test;
        let target = match (self.named(path, position), self.surroundings, position) {
            (Named::Local, _, _) => return,
            (_, around, Position::Value) if around.is_quotation() => return,
            (Named::Unclear, _, _)
            | (_, Surroundings::Attribute | Surroundings::Quoted | Surroundings::Spelled, _)
            | (_, Surroundings::MacroSyntax, Position::HandedOn)
            | (_, Surroundings::Macro | Surroundings::MacroSyntax, Position::Value) => {
                &mut self.possible
            }
            (_, Surroundings::Code, Position::Value) => &mut self.values,
            (_, _, Position::Call | Position::HandedOn | Position::Method) => &mut self.names,
        };
        target.in_test = in_test;
        record_expr_path(target, &self.declared.modules, path);
    }

    /// Record what an own macro is handed by name.
    /// Trivial: one record in the current context.
    pub(super) fn record_handed_to_macro(&mut self, path: &syn::Path) {
        self.handed.in_test = self.names.in_test;
        record_expr_path(&mut self.handed, &self.declared.modules, path);
    }

    /// A function handed on — as an argument (`.for_each(some_fn)`) or a field
    /// value — counts as called: whoever receives it is there to call it.
    /// Operation: unwrapping, own call in the closure.
    pub(super) fn record_handed_on(&mut self, expr: &syn::Expr) {
        if let Some(path) = bare_path(expr) {
            self.record(path, Position::HandedOn);
        }
    }
}
