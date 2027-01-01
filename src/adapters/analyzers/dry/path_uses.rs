//! Which set a path goes into: by what it stands for, its position, and what
//! surrounds it.

use std::collections::HashSet;

use super::call_kinds::CallKind;
use super::call_targets::CallTargetCollector;
use super::expr_shape::bare_expr_path;
use super::locals::Named;
use super::macro_input::Surroundings;
use super::split_names::SplitNames;
use super::use_bindings::leaf_head;
use crate::adapters::shared::declared_function::scoped_key;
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
/// `kind` is what the use says about what it runs.
/// Operation: segment shape, a few inserts, own call in the operand.
fn record_expr_path(
    names: &mut SplitNames,
    modules: &HashSet<String>,
    path: &syn::Path,
    kind: CallKind,
) {
    let segments: Vec<_> = path
        .segments
        .iter()
        .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string())
        .collect();
    let Some(last) = segments.last() else {
        return;
    };
    names.note_kind(last, kind);
    names.target().insert(last.clone());
    if let Some(qualifier) = segments.len().checked_sub(2).map(|i| &segments[i]) {
        names.target().insert(format!("{qualifier}::{last}"));
    }
    // The head is this very use, whose kind is noted above.
    if let Some(head) = leaf_head(&segments, modules) {
        names.heads.set(names.in_test).insert(head.clone());
        names.target().insert(head.clone());
    }
}

impl CallTargetCollector {
    /// What a bare name stands for. Generated code does not see the locals
    /// around the quotation.
    /// Operation: exemption + lookup, own call in the closure.
    pub(super) fn named_bare(&self, name: &str) -> Named {
        let lookup = || self.locals.lookup(name, self.names.in_test);
        if self.surroundings.is_quotation() {
            return Named::Function;
        }
        match lookup() {
            // Which item a `use … as` gives this name is a resolver's
            // question (`--scip`): here any it may be, never certainly one.
            Named::Function if self.declared.aliases.contains(name) => Named::Unclear,
            named => named,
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
        let lookup =
            |name: &syn::Ident| self.named_bare(&syn::ext::IdentExt::unraw(name).to_string());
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
        self.record_kind(path, position, None);
    }

    /// `record` for a path an expression is: one behind a type (`<B>::q`)
    /// may name a method or a free function alike.
    /// Trivial: one call.
    pub(super) fn record_expr(&mut self, expr: &syn::ExprPath, position: Position) {
        let behind_type = expr.qself.as_ref().map(|_| CallKind::Either);
        self.record_kind(&expr.path, position, behind_type);
    }

    /// `record` with what the use says about what it runs, if that is known
    /// beforehand.
    /// Operation: set choice, own calls in the operands.
    fn record_kind(&mut self, path: &syn::Path, position: Position, kind: Option<CallKind>) {
        let in_test = self.names.in_test;
        let kind = kind.unwrap_or_else(|| self.kind_of(path, position));
        // A method name is never a local.
        let by_name = !matches!(position, Position::Method);
        let scoped = by_name.then(|| self.block_function(path)).flatten();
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
        match scoped {
            Some(key) => {
                target.note_kind(&key, kind);
                target.target().insert(key);
            }
            None => record_expr_path(target, &self.declared.modules, path, kind),
        }
    }

    /// The key of the function a block declares that `path` means here, if
    /// it is one (see `scoped_key`): `q`, or `inner::q` and `S::q` for a
    /// function of a module or an `impl` the block declares. Generated code
    /// does not see it.
    /// Operation: lookup, no own calls.
    pub(super) fn block_function(&self, path: &syn::Path) -> Option<String> {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string())
            .collect();
        // `S::<u16>::q` may be another `impl`'s than the block's `S<u8>::q`;
        // `leaf::<X>()` is still the block's `leaf`.
        let before = path.segments.len().saturating_sub(1);
        let typed = path
            .segments
            .iter()
            .take(before)
            .any(|s| !s.arguments.is_none());
        let name = segments
            .last()
            .filter(|_| path.leading_colon.is_none() && !typed)?;
        let quoted = self.surroundings.is_quotation();
        let spelled = segments.join("::");
        let at = (!quoted).then(|| self.locals.function_at(&spelled, self.names.in_test));
        at.flatten().map(|at| scoped_key(name, &self.file, at))
    }

    /// What a use of `path` in `position` says about what it runs: a method
    /// call runs a method; a use by a bare name or through a module, a free
    /// function — no method can be named so. That holds for plain Rust and
    /// the input of the standard library's macros; any other macro may make
    /// of a name what it likes (`check!(q)` may call `x.q()`). What may be a
    /// type in front of the name may mean either: a qualifier is a module
    /// only where a module of that name is declared and no type, whatever
    /// its case (`M::q()` on a `mod M`; `b::q` on a `struct b` may be either,
    /// even with a `mod b` somewhere else).
    /// Operation: shape checks, no own calls.
    fn kind_of(&self, path: &syn::Path, position: Position) -> CallKind {
        let as_written = self.surroundings == Surroundings::Code;
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string())
            .collect();
        let declared = &self.declared;
        let is_type = |name: &String| {
            declared.structs.contains(name)
                || declared.traits.contains(name)
                || declared.enums.contains_key(name)
                || declared.other_types.contains(name)
        };
        // A bare name has no qualifier and is called through no type.
        let through_module = segments.iter().rev().nth(1).is_none_or(|qualifier| {
            matches!(qualifier.as_str(), "crate" | "self" | "super")
                || (declared.modules.contains(qualifier) && !is_type(qualifier))
        });
        match position {
            Position::Method if as_written => CallKind::Method,
            Position::Method => CallKind::Either,
            _ if as_written && through_module => CallKind::Free,
            _ => CallKind::Either,
        }
    }

    /// Record what an own macro is handed by name.
    /// Trivial: one record in the current context.
    pub(super) fn record_handed_to_macro(&mut self, path: &syn::Path) {
        self.handed.in_test = self.names.in_test;
        let modules = &self.declared.modules;
        record_expr_path(&mut self.handed, modules, path, CallKind::Either);
    }

    /// A function handed on — as an argument (`.for_each(some_fn)`) or a field
    /// value — counts as called: whoever receives it is there to call it.
    /// Operation: unwrapping, own call in the closure.
    pub(super) fn record_handed_on(&mut self, expr: &syn::Expr) {
        if let Some(path) = bare_expr_path(expr) {
            self.record_expr(path, Position::HandedOn);
        }
    }
}
