//! The values a body binds by name: a parameter (`a: fn(u8) -> u8`), a `let`
//! (`let a = |v| v;`), a closure's parameter. A call of such a name calls the
//! value, not a free function of that name (R4-15).

use syn::ext::IdentExt;

use super::local_items::{Kind, LocalFn};

/// The names `pat` binds, as values of the scope it stands in.
/// Operation: pattern walk.
pub(crate) fn bound_by(pat: &syn::Pat) -> Vec<LocalFn> {
    let mut names = Vec::new();
    let mut todo = vec![pat];
    while let Some(pat) = todo.pop() {
        match pat {
            syn::Pat::Ident(p) => {
                names.push(p.ident.unraw().to_string());
                todo.extend(p.subpat.as_ref().map(|(_, sub)| &**sub));
            }
            syn::Pat::Type(p) => todo.push(&p.pat),
            syn::Pat::Reference(p) => todo.push(&p.pat),
            syn::Pat::Paren(p) => todo.push(&p.pat),
            syn::Pat::Tuple(p) => todo.extend(p.elems.iter()),
            syn::Pat::TupleStruct(p) => todo.extend(p.elems.iter()),
            syn::Pat::Slice(p) => todo.extend(p.elems.iter()),
            syn::Pat::Or(p) => todo.extend(p.cases.iter()),
            syn::Pat::Struct(p) => todo.extend(p.fields.iter().map(|f| &*f.pat)),
            _ => {}
        }
    }
    let value = |spelling: String| LocalFn {
        spelling,
        kind: Kind::Value,
    };
    names.into_iter().map(value).collect()
}

/// The names a function's parameters bind.
/// Operation: flat map over the typed inputs, own call in the closure.
pub(crate) fn parameters_of(sig: &syn::Signature) -> Vec<LocalFn> {
    let bound = |pat: &syn::Pat| bound_by(pat);
    let typed = sig.inputs.iter().filter_map(|input| match input {
        syn::FnArg::Typed(t) => Some(&*t.pat),
        syn::FnArg::Receiver(_) => None,
    });
    typed.flat_map(bound).collect()
}

/// Whether `spelled`, where `visible` holds (outermost scope first), names a
/// value the body binds: the nearest scope that has the name decides, and a
/// function, an import or a module there is no value.
/// Operation: scan from the innermost scope.
pub(crate) fn names_a_value(visible: &[Vec<LocalFn>], spelled: &str) -> bool {
    let named = |f: &&LocalFn| f.spelling == spelled;
    let nearest = visible.iter().rev().find_map(|scope| {
        let mut found = scope.iter().filter(named).peekable();
        found.peek()?;
        Some(found.any(|f| f.kind == Kind::Value))
    });
    nearest.unwrap_or(false)
}
