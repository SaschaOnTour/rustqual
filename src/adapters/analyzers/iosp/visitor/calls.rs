//! Calls in a body: a free function's or a method's, as an own call where it
//! is the workspace's, written as its imports write it.

use syn::spanned::Spanned;
use syn::{Expr, ExprCall, ExprMethodCall};

use super::BodyVisitor;
use crate::adapters::analyzers::iosp::import_paths::through_imports;
use crate::adapters::analyzers::iosp::types::{CallOccurrence, WrittenCall};
use crate::adapters::analyzers::iosp::value_bindings::names_a_value;
use crate::adapters::shared::path_segments;

/// Free-function calls: record own-function calls (honouring leniency and
/// `allow_recursion`), then recurse. Operation: name resolution + own-call push.
pub(super) fn walk_call(v: &mut BodyVisitor<'_>, expr: &Expr) {
    // The predicate own-calls live in a closure so this stays an Operation
    // (closure-internal calls are lenient), not an IOSP Violation.
    // A call is the workspace's as written or as its imports write it
    // (`invoke` after `use crate::m::a as invoke;`); the latter is kept for
    // resolving it.
    let resolve = |s: &BodyVisitor<'_>, func: &Expr| -> Option<(CallOccurrence, WrittenCall)> {
        if s.in_lenient_nested_context() {
            return None;
        }
        let name = BodyVisitor::extract_call_name(func)?;
        let recursive = s.config.allow_recursion && s.is_recursive_call(&name);
        let typed = with_own_type(s, &name);
        let through = through_imports(&s.visible, typed.as_deref().unwrap_or(&name));
        let path = through.and_then(|(p, within)| s.own_through(&p, within).then_some(p));
        let value = names_a_value(&s.visible, &name);
        let through_trait = through_trait(func);
        let own = !value && (path.is_some() || own_as_written(s, func, &name));
        let written = WrittenCall {
            path: completed(func, path).unwrap_or_else(|| name.clone()),
            through_trait,
        };
        // A call through a trait is no call of what a body declares under
        // the name it is read as (`<S as T>::a` is read `S::a`, an inherent
        // `S::a` of the body beside it): it goes to the resolver, which
        // knows it goes through a trait.
        let occurrence = CallOccurrence {
            local: (!through_trait).then(|| s.local_target(&name)).flatten(),
            name,
            line: func.span().start().line,
        };
        (!recursive && own).then_some((occurrence, written))
    };
    let through = |s: &BodyVisitor<'_>, func: &Expr| trait_call(s, func);
    if let Expr::Call(ExprCall { func, .. }) = expr {
        if let Some(name) = through(v, func) {
            v.trait_calls.push(name);
        }
        if let Some((occ, written)) = resolve(v, func) {
            // A call only a function declared in a body answers is drawn by
            // its place; its spelling says nothing of a namesake's call.
            let only_local = occ.local.as_ref().is_some_and(|l| l.only);
            if !only_local {
                v.call_paths.push((occ.name.clone(), written));
            }
            v.own_calls.push(occ);
        }
    }
    syn::visit::visit_expr(v, expr);
}

/// `Self::new` in an `impl` of `S` as `S::new`, which an import of `S`
/// rewrites as it would `S::new`; `None` for a call not through `Self::`.
/// Operation: string surgery.
fn with_own_type(s: &BodyVisitor<'_>, name: &str) -> Option<String> {
    let own_type = s.parent_type.as_deref().map(|t| {
        t.split('<')
            .next()
            .unwrap_or(t)
            .trim()
            .trim_start_matches("r#")
    });
    name.strip_prefix("Self::")
        .zip(own_type)
        .map(|(rest, own)| format!("{own}::{rest}"))
}

/// The path a call is resolved as, with what its imports leave out: the
/// type's arguments (`G::<u8>::mk`, also behind an import:
/// `crate::model::G<u8>::mk`). They keep two calls written with different
/// arguments two paths; the resolver reads them as one (no `impl` is told
/// apart by how its arguments are written).
/// Operation: an optional addition.
fn completed(func: &Expr, path: Option<String>) -> Option<String> {
    match (path, with_type_arguments(func)) {
        (Some(path), Some(typed)) => Some(retyped(&path, &typed)),
        (path, typed) => path.or(typed),
    }
}

/// Whether the call of `func`, written `name`, is the workspace's as it is
/// written: a path the scope knows that no `use` brings in from outside.
/// Operation: a shape test and lookups.
fn own_as_written(s: &BodyVisitor<'_>, func: &Expr, name: &str) -> bool {
    // `<S>::a` has a leading `::` to syn too, behind its type.
    let extern_path =
        matches!(func, Expr::Path(p) if p.path.leading_colon.is_some() && p.qself.is_none());
    s.scope.is_own_function(name) && !s.imported_from_outside(name, extern_path)
}

/// The name a call through a trait calls (`a` of `<&S as T>::r#a`), where
/// the walk counts calls, read off the path's last segment: whatever the
/// type, a reference or a tuple, the name is enough to link a ring (#89
/// R11-04). It is an own call only as the same call written without the
/// trait would be (`<u64 as From<u8>>::from` is no more one than
/// `u64::from`); the name is kept apart as a link of a ring.
/// Operation: shape match, unrawed name.
fn trait_call(s: &BodyVisitor<'_>, func: &Expr) -> Option<String> {
    let traced = !s.in_lenient_nested_context();
    match BodyVisitor::peeled(func) {
        Expr::Path(syn::ExprPath {
            qself: Some(q),
            path,
            ..
        }) if traced && q.position > 0 => {
            let last = path.segments.last()?;
            Some(syn::ext::IdentExt::unraw(&last.ident).to_string())
        }
        _ => None,
    }
}

/// Whether a qualified path names a trait (`<S as T>::a`, not `<S>::a`),
/// through parentheses and a reference as the call's path is read
/// (`(&<S as T>::a)(x)`).
/// Operation: shape match.
fn through_trait(func: &Expr) -> bool {
    matches!(
        BodyVisitor::peeled(func),
        Expr::Path(syn::ExprPath { qself: Some(q), .. }) if q.position > 0
    )
}

/// The path `func` calls with the arguments of its segments, whitespace
/// left out (`G<u8>::mk` for `G::<u8>::mk`, `<G<u8>>::mk`, `(&G::<u8>::mk)`);
/// `None` where no segment has any.
/// Operation: segment formatting.
fn with_type_arguments(func: &Expr) -> Option<String> {
    let segments = BodyVisitor::call_segments(func)?;
    let typed = segments.iter().any(|(_, args)| args.is_some());
    let segment = |(name, args): &(String, Option<String>)| match args {
        Some(args) => format!("{name}<{args}>"),
        None => name.clone(),
    };
    let segments: Vec<String> = segments.iter().map(segment).collect();
    typed.then(|| segments.join("::"))
}

/// `path` with the arguments `typed` writes for its type, where the two
/// name the same function: `crate::model::G::mk` and `G<u8>::mk` give
/// `crate::model::G<u8>::mk`, and so do `Alias<u8>::mk` after `use G as
/// Alias` (the import wrote the type's own name into `path`).
/// Operation: segment comparison.
fn retyped(path: &str, typed: &str) -> String {
    let mut segments: Vec<String> = path_segments::segments(path)
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut written = path_segments::segments(typed).into_iter().rev();
    let (Some(name), Some(ty)) = (written.next(), written.next()) else {
        return path.to_string();
    };
    let base = |s: &str| s.split('<').next().unwrap_or(s).to_string();
    let at = segments.len().saturating_sub(2);
    let arguments = ty.find('<').map(|from| &ty[from..]);
    let fits = segments.len() >= 2 && segments.last().map(String::as_str) == Some(name);
    match (fits, arguments) {
        (true, Some(arguments)) => {
            segments[at] = format!("{}{arguments}", base(&segments[at]));
            segments.join("::")
        }
        _ => path.to_string(),
    }
}

/// Method calls: error-handling counts (always) + own-method calls (honouring
/// leniency, iterator adaptors, and `allow_recursion`), then recurse.
/// Operation: method-name classification + own-call push.
pub(super) fn walk_method_call(v: &mut BodyVisitor<'_>, expr: &Expr) {
    let Expr::MethodCall(ExprMethodCall {
        method, receiver, ..
    }) = expr
    else {
        return;
    };
    let method_name = syn::ext::IdentExt::unraw(method).to_string();
    // Error handling: count in ALL contexts (including closures)
    match method_name.as_str() {
        "unwrap" => v.unwrap_count += 1,
        "expect" => v.expect_count += 1,
        _ => {}
    }
    // Predicate own-calls hidden in a closure (lenient) — keeps this an Operation.
    let resolve = |s: &BodyVisitor<'_>| -> Option<CallOccurrence> {
        if s.in_lenient_nested_context() {
            return None;
        }
        let is_iterator = BodyVisitor::is_iterator_method(&method_name);
        let recursive = s.config.allow_recursion && s.is_recursive_call(&method_name);
        let skip = (is_iterator && !s.config.strict_iterator_chains) || recursive;
        let name = format!(".{method_name}()");
        (!skip && s.is_type_resolved_own_method(&method_name, receiver)).then(|| CallOccurrence {
            local: s.local_target(&name),
            name,
            line: method.span().start().line,
        })
    };
    if let Some(occ) = resolve(v) {
        v.own_calls.push(occ);
    }
    syn::visit::visit_expr(v, expr);
}
