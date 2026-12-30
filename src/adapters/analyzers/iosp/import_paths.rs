//! How a path a call writes goes through the `use`s around it: what it
//! names as they write it, where an import of its head comes from, and
//! whether its head is a module of the workspace.

use std::collections::HashSet;

use super::local_items::{Kind, LocalFn};

/// A glob that may bring in a function of the workspace: not one from
/// `std`, `core` or `alloc`, nor of a type's items (`use Kind::*`).
/// Operation: root check.
pub(crate) fn is_workspace_glob(f: &LocalFn) -> bool {
    match &f.kind {
        Kind::Glob { root } => {
            let root = root.trim_start_matches("::");
            !matches!(root, "std" | "core" | "alloc") && !root.starts_with(char::is_uppercase)
        }
        _ => false,
    }
}

/// `spelled` as its imports write it: the head replaced by the path the
/// nearest `use` of that name brings in, as often as that leads to another
/// one (`crate::m::a` for `invoke` after `use crate::m::a as invoke;`,
/// `crate::m::a` for `alias::a` after `use crate::m as alias;`, `S::a` for
/// `Alias::a` after `use S as Alias;`), with the scopes the last `use`
/// stands in, where the new head means what it means. `None` where no `use`
/// brings in its head, a method call, and a path from
/// `crate`/`self`/`super`/`Self`.
/// Operation: scan from the innermost scope, at most once per import.
pub(crate) fn through_imports(visible: &[Vec<LocalFn>], spelled: &str) -> Option<(String, usize)> {
    let mut path = spelled.to_string();
    let mut changed = false;
    let mut within = visible.len();
    for _ in 0..visible.iter().map(Vec::len).sum::<usize>() {
        let (head, rest) = path.split_once("::").unwrap_or((path.as_str(), ""));
        if path.starts_with('.') || matches!(head, "crate" | "self" | "super" | "Self") {
            break;
        }
        let named = |f: &&LocalFn| f.spelling == head;
        // A glob from the workspace nearer than any import of the head may
        // bring it in: what it names is not known.
        let nearest = visible[..within]
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, scope)| match scope.iter().find(named) {
                Some(f) => Some(Some((at, f))),
                None => scope.iter().any(is_workspace_glob).then_some(None),
            })
            .flatten();
        let Some((at, Kind::Import { path: imported, .. })) = nearest.map(|(at, f)| (at, &f.kind))
        else {
            break;
        };
        let mut joined = imported.join("::");
        if !rest.is_empty() {
            joined = format!("{joined}::{rest}");
        }
        if joined == path {
            break;
        }
        path = joined;
        changed = true;
        within = at + 1;
    }
    changed.then_some((path, within))
}

/// The segment the `use` that brings in the head of `spelled` starts at, if
/// the nearest name of that head in `visible` is an import: `std` for
/// `io::Error::new` after `use std::io;`. `None` where a function or nothing
/// declares it, and where only a glob may.
/// Operation: scan from the innermost scope.
pub(crate) fn import_root<'a>(visible: &'a [Vec<LocalFn>], spelled: &str) -> Option<&'a str> {
    let head = spelled.split("::").next().unwrap_or(spelled);
    let named = |f: &&'a LocalFn| f.spelling == head;
    let nearest = visible
        .iter()
        .rev()
        .find_map(|scope| scope.iter().find(named))?;
    match &nearest.kind {
        Kind::Import { root, .. } => Some(root.as_str()),
        _ => None,
    }
}

/// Whether `head`, the first name of a path, is a module of the workspace
/// where `visible` holds (outermost scope first): one declared in a scope
/// around the call, or one a `use` brings in from `crate`/`self`/`super` or
/// from such a module, whose own first name is resolved where that `use`
/// stands, never nearer the call. A name nothing in scope declares is a crate
/// (`png::Encoder` in `codecs/png.rs`). A glob from the workspace
/// (`use super::*`) or a lone `use dom;` (the 2015 form of a module import; a
/// crate needs none in 2018) brings in a module if the workspace declares one
/// of that name (`modules`); a glob from elsewhere is looked past. Of two
/// imports of one name (`cfg` variants) one from the workspace decides.
/// Trivial: one call with the step budget.
pub(crate) fn module_in_scope(
    visible: &[Vec<LocalFn>],
    modules: &HashSet<String>,
    head: &str,
) -> bool {
    let steps = visible.iter().map(Vec::len).sum();
    module_within(visible, modules, head, steps)
}

/// `module_in_scope` with at most `steps` imports followed, so that imports
/// naming each other in one scope (`use a as b; use b as a;`, which rustc
/// rejects) end too.
/// Operation: scan from the innermost scope, recursion on the import root.
// qual:recursive
fn module_within(
    visible: &[Vec<LocalFn>],
    modules: &HashSet<String>,
    head: &str,
    steps: usize,
) -> bool {
    let from_workspace = |root: &str| matches!(root, "crate" | "self" | "super");
    let Some(steps) = steps.checked_sub(1) else {
        return false;
    };
    for (at, scope) in visible.iter().enumerate().rev() {
        let named: Vec<&LocalFn> = scope.iter().filter(|f| f.spelling == head).collect();
        let resolve =
            |root: &str, within: &[Vec<LocalFn>]| module_within(within, modules, root, steps);
        let own = |f: &&LocalFn| match &f.kind {
            Kind::Module => true,
            Kind::Import {
                root, lone: true, ..
            } if root == head => modules.contains(head),
            Kind::Import { root, .. } if root.starts_with("::") => false,
            Kind::Import { root, .. } if root == head => resolve(root, &visible[..at]),
            Kind::Import { root, .. } => from_workspace(root) || resolve(root, &visible[..=at]),
            _ => false,
        };
        let declared = named
            .iter()
            .any(|f| matches!(f.kind, Kind::Module | Kind::Import { .. }));
        if declared {
            return named.iter().any(own);
        }
        let mut globs = scope.iter().filter_map(|f| match &f.kind {
            Kind::Glob { root } => Some(root.as_str()),
            _ => None,
        });
        if globs.any(from_workspace) && modules.contains(head) {
            return true;
        }
    }
    false
}

/// A trait path as the code where it stands means it: its segments, raw
/// names unrawed, rewritten through the imports `visible` there, with the
/// arguments of its last segment (`crate::m::T<u8>` for `Alias<u8>` after
/// `use crate::m::T as Alias`). The call `<S as Alias>::a()` and the
/// `impl Alias for S` it reaches are read alike, so they name one trait.
/// A path with a leading `::` names a crate and goes through nothing.
/// Returns the path through the imports and the path as written: an import
/// of that name may bind a value or a macro, not the trait, which the
/// spelling alone cannot tell.
/// Operation: segment formatting, own call in a closure.
pub(crate) fn trait_as_imported(
    segments: &[&syn::PathSegment],
    leading_colon: bool,
    visible: &[Vec<LocalFn>],
) -> (String, String) {
    use quote::ToTokens;
    use syn::ext::IdentExt;
    let names: Vec<String> = segments
        .iter()
        .map(|s| s.ident.unraw().to_string())
        .collect();
    let arguments = match segments.last().map(|s| &s.arguments) {
        None | Some(syn::PathArguments::None) => String::new(),
        Some(args) => {
            let text = args.to_token_stream().to_string();
            text.chars().filter(|c| !c.is_whitespace()).collect()
        }
    };
    let plain = names.join("::");
    let through = |plain: &str| through_imports(visible, plain).map(|(p, _)| p);
    let spelled = match leading_colon {
        true => format!("::{plain}{arguments}"),
        false => format!("{plain}{arguments}"),
    };
    let imported = match leading_colon {
        true => spelled.clone(),
        false => format!("{}{arguments}", through(&plain).unwrap_or(plain)),
    };
    (imported, spelled)
}
