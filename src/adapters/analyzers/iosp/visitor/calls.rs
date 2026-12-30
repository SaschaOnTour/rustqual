//! Calls in a body: a free function's or a method's, as an own call where it
//! is the workspace's, written as its imports write it.

use syn::spanned::Spanned;
use syn::{Expr, ExprCall, ExprMethodCall};

use super::BodyVisitor;
use crate::adapters::analyzers::iosp::import_paths::through_imports;
use crate::adapters::analyzers::iosp::types::CallOccurrence;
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
    let resolve = |s: &BodyVisitor<'_>, func: &Expr| -> Option<(CallOccurrence, Option<String>)> {
        if s.in_lenient_nested_context() {
            return None;
        }
        let name = BodyVisitor::extract_call_name(func)?;
        let recursive = s.config.allow_recursion && s.is_recursive_call(&name);
        // `<S>::a` has a leading `::` to syn too, behind its type.
        let extern_path =
            matches!(func, Expr::Path(p) if p.path.leading_colon.is_some() && p.qself.is_none());
        let own_as = |call: &str| {
            s.scope.is_own_function(call) && !s.imported_from_outside(call, extern_path)
        };
        // `Self::new` in an `impl` of an imported `S` is that import's `S::new`.
        let own_type = s.parent_type.as_deref().map(|t| {
            t.split('<')
                .next()
                .unwrap_or(t)
                .trim()
                .trim_start_matches("r#")
        });
        let typed = name
            .strip_prefix("Self::")
            .zip(own_type)
            .map(|(rest, own)| format!("{own}::{rest}"));
        let through = through_imports(&s.visible, typed.as_deref().unwrap_or(&name));
        let path = through.and_then(|(p, within)| s.own_through(&p, within).then_some(p));
        let value = names_a_value(&s.visible, &name);
        let own = !value && (path.is_some() || own_as(&name));
        let path = completed(func, path, &name);
        let occurrence = CallOccurrence {
            local: s.local_target(&name),
            name,
            line: func.span().start().line,
        };
        (!recursive && own).then_some((occurrence, path))
    };
    if let Expr::Call(ExprCall { func, .. }) = expr {
        if let Some((occ, path)) = resolve(v, func) {
            // A call only a function declared in a body answers is drawn by
            // its place; its spelling says nothing of a namesake's call.
            let only_local = occ.local.as_ref().is_some_and(|l| l.only);
            if !only_local {
                let written = path.unwrap_or_else(|| occ.name.clone());
                v.call_paths.push((occ.name.clone(), written));
            }
            v.own_calls.push(occ);
        }
    }
    syn::visit::visit_expr(v, expr);
}

/// The path a call is resolved as, with what its imports leave out: the
/// type's arguments (`G::<u8>::mk`, also behind an import:
/// `crate::model::G<u8>::mk`), which say which `impl`, and the trait of
/// `<S as T>::a` (`S::a@T`).
/// Operation: two optional additions.
fn completed(func: &Expr, path: Option<String>, name: &str) -> Option<String> {
    let path = match (path, with_type_arguments(func)) {
        (Some(path), Some(typed)) => Some(retyped(&path, &typed)),
        (path, typed) => path.or(typed),
    };
    match named_trait(func) {
        Some(t) => Some(format!("{}@{t}", path.as_deref().unwrap_or(name))),
        None => path,
    }
}

/// The trait a qualified path names (`T` of `<S as T>::a`).
/// Operation: shape match.
fn named_trait(func: &Expr) -> Option<String> {
    use syn::ext::IdentExt;
    let Expr::Path(syn::ExprPath {
        qself: Some(q),
        path,
        ..
    }) = func
    else {
        return None;
    };
    let at = q.position.checked_sub(1)?;
    path.segments.get(at).map(|s| s.ident.unraw().to_string())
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
