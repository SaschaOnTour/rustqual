//! The functions a block declares, as a call in that block can spell them.
//! A call that sees one is resolved by where it stands: a local `fn b` hides
//! every other `b` there, and is seen nowhere else (#76, #89 R3-04).

use std::collections::HashSet;

use crate::domain::analysis_data::LocalCall;

/// A name a block, a module or a file brings into scope: a function it
/// declares, how a call spells it and where its name stands, or a name a
/// `use` brings in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalFn {
    spelling: String,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Declared at this place. A local `fn b` hides any other `b`, and
    /// `S::b` of a local `impl S` any other `S::b`; a method call `.b()` may
    /// be another type's.
    Function { place: (usize, usize), hides: bool },
    /// An `extern` function declared here: it hides any other of its name,
    /// and nothing analysed answers a call of it.
    Foreign,
    /// Brought in by a `use` whose path starts at `root` (`::name` for a
    /// leading colon): it hides a function of its name declared further out.
    Import { root: String, lone: bool },
    /// A glob `use` whose path starts at `root`: it may bring in any name.
    Glob { root: String },
    /// A module declared here (`mod m;`, `mod m {}`): a path starting at its
    /// name goes through the workspace.
    Module,
}

/// The names `block` brings into scope itself: `b` for `fn b`, `S::b` (and
/// `.b()` if it takes `self`) for a function of `impl S`, `m::b` for one of
/// `mod m`, and what its `use`s import. What these declare in turn is seen
/// inside them only.
/// Trivial: one call.
pub(crate) fn declared_in(block: &syn::Block) -> Vec<LocalFn> {
    let items = block.stmts.iter().filter_map(|stmt| match stmt {
        syn::Stmt::Item(item) => Some(item),
        _ => None,
    });
    declared_among(items)
}

/// The names `items` bring into scope, as `declared_in` has them.
/// Operation: item dispatch, own calls in closures.
pub(crate) fn declared_among<'a>(
    items: impl Iterator<Item = &'a syn::Item> + Clone,
) -> Vec<LocalFn> {
    let (of_impl, of_mod, of_use) = (impl_functions, mod_functions, imported_by);
    let modules = modules_among(items.clone());
    items
        .flat_map(|item| match item {
            syn::Item::Fn(f) => vec![local_fn(f.sig.ident.to_string(), &f.sig.ident, true)],
            syn::Item::Impl(i) => of_impl(i),
            syn::Item::Mod(m) => of_mod(m),
            syn::Item::Use(u) => of_use(u),
            syn::Item::ForeignMod(m) => foreign_functions(m),
            _ => Vec::new(),
        })
        .chain(modules)
        .collect()
}

/// The names the `use`s among `items` import, and the modules they declare:
/// what a file or a module outside any body brings into scope beside the
/// functions everyone can spell.
/// Operation: filter + flat map, own calls in closures.
pub(crate) fn imported_among(items: &[syn::Item]) -> Vec<LocalFn> {
    let of_use = |u: &syn::ItemUse| imported_by(u);
    let uses = items.iter().filter_map(|item| match item {
        syn::Item::Use(u) => Some(u),
        _ => None,
    });
    let modules = modules_among(items.iter());
    uses.flat_map(of_use).chain(modules).collect()
}

/// The functions an `extern` block declares.
/// Operation: filter + map.
fn foreign_functions(block: &syn::ItemForeignMod) -> Vec<LocalFn> {
    let named = |item: &syn::ForeignItem| match item {
        syn::ForeignItem::Fn(f) => Some(LocalFn {
            spelling: f.sig.ident.to_string(),
            kind: Kind::Foreign,
        }),
        _ => None,
    };
    block.items.iter().filter_map(named).collect()
}

/// The modules `items` declare, by name.
/// Operation: filter + map.
fn modules_among<'a>(items: impl Iterator<Item = &'a syn::Item>) -> Vec<LocalFn> {
    let named = |item: &syn::Item| match item {
        syn::Item::Mod(m) => Some(LocalFn {
            spelling: m.ident.to_string(),
            kind: Kind::Module,
        }),
        _ => None,
    };
    items.filter_map(named).collect()
}

/// The names one `use` imports, each with the segment its path starts at.
/// Operation: tree walk over the leaf shapes.
fn imported_by(node: &syn::ItemUse) -> Vec<LocalFn> {
    let mut out = Vec::new();
    // A leading `::` names a crate: its root is kept as `::name`.
    let colon = if node.leading_colon.is_some() {
        "::"
    } else {
        ""
    };
    let mut stack = vec![(&node.tree, None::<String>, None::<String>)];
    while let Some((tree, root, parent)) = stack.pop() {
        let import = |name: &syn::Ident, root: &Option<String>| {
            let named = match (name == "self", &parent) {
                (true, Some(parent)) => parent.clone(),
                _ => name.to_string(),
            };
            let lone = root.is_none();
            let root = root.clone().unwrap_or_else(|| format!("{colon}{named}"));
            LocalFn {
                spelling: named,
                kind: Kind::Import { root, lone },
            }
        };
        match tree {
            syn::UseTree::Path(p) => {
                let root = root.or_else(|| Some(format!("{colon}{}", p.ident)));
                stack.push((&p.tree, root, Some(p.ident.to_string())));
            }
            syn::UseTree::Name(n) => out.push(import(&n.ident, &root)),
            syn::UseTree::Rename(r) => {
                let mut renamed = import(&r.ident, &root);
                renamed.spelling = r.rename.to_string();
                out.push(renamed);
            }
            syn::UseTree::Glob(_) => out.push(LocalFn {
                spelling: String::new(),
                kind: Kind::Glob {
                    root: root.clone().unwrap_or_default(),
                },
            }),
            syn::UseTree::Group(g) => {
                let each = g.items.iter().map(|t| (t, root.clone(), parent.clone()));
                stack.extend(each);
            }
        }
    }
    out
}

/// A function of `ident`'s place, called `spelling`.
/// Trivial: struct construction.
fn local_fn(spelling: String, ident: &syn::Ident, hides: bool) -> LocalFn {
    let start = ident.span().start();
    let place = (start.line, start.column);
    LocalFn {
        spelling,
        kind: Kind::Function { place, hides },
    }
}

/// `S::b` for each function of `impl S`, and `.b()` for one taking `self`.
/// Operation: one pass over the items, own calls in closures.
fn impl_functions(block: &syn::ItemImpl) -> Vec<LocalFn> {
    let one = |spelling: String, ident: &syn::Ident, hides: bool| local_fn(spelling, ident, hides);
    let syn::Type::Path(own) = &*block.self_ty else {
        return Vec::new();
    };
    let Some(own) = own.path.segments.last().map(|s| s.ident.to_string()) else {
        return Vec::new();
    };
    let functions = block.items.iter().filter_map(|item| match item {
        syn::ImplItem::Fn(f) => Some(&f.sig),
        _ => None,
    });
    functions
        .flat_map(|f| {
            let typed = one(format!("{own}::{}", f.ident), &f.ident, true);
            let method = f
                .receiver()
                .map(|_| one(format!(".{}()", f.ident), &f.ident, false));
            std::iter::once(typed).chain(method)
        })
        .collect()
}

/// `m::b` for each function of an inline `mod m`.
/// Operation: one pass over the items, own call in a closure.
fn mod_functions(module: &syn::ItemMod) -> Vec<LocalFn> {
    let one = |f: &syn::Ident| local_fn(format!("{}::{f}", module.ident), f, true);
    let items = module.content.iter().flat_map(|(_, items)| items);
    let functions = items.filter_map(|item| match item {
        syn::Item::Fn(f) => Some(&f.sig.ident),
        _ => None,
    });
    functions.map(one).collect()
}

/// What the call `spelled` reaches among the functions `visible` declares
/// (outermost scope first): the innermost declaration that hides, or else
/// every method of that name. `None` where it sees none, or where an import
/// nearer than any such function may bring the name in. An `extern`
/// function declared nearer is reached with no place: nothing analysed.
/// Operation: scans from the innermost scope.
pub(crate) fn target_of(visible: &[Vec<LocalFn>], spelled: &str) -> Option<LocalCall> {
    let method = spelled.starts_with('.');
    let head = spelled.split("::").next().unwrap_or(spelled);
    let mut hiding = None;
    let mut foreign = false;
    for scope in visible.iter().rev() {
        // An `extern` function is reached and judged nowhere: no places.
        let is_foreign = |f: &LocalFn| f.kind == Kind::Foreign && f.spelling == spelled;
        if scope.iter().any(is_foreign) {
            foreign = true;
            hiding = Some(Vec::new());
            break;
        }
        let found: Vec<(usize, usize)> = scope
            .iter()
            .filter_map(|f| match f.kind {
                Kind::Function { place, hides: true } if f.spelling == spelled => Some(place),
                _ => None,
            })
            .collect();
        if !found.is_empty() {
            hiding = Some(found);
            break;
        }
        let imports = |f: &LocalFn| match f.kind {
            Kind::Import { .. } => f.spelling == head,
            Kind::Glob { .. } => true,
            Kind::Function { .. } | Kind::Module | Kind::Foreign => false,
        };
        if !method && scope.iter().any(imports) {
            return None;
        }
    }
    let methods = || -> Vec<(usize, usize)> {
        let all = visible.iter().flatten().filter(|f| f.spelling == spelled);
        let places = all.filter_map(|f| match f.kind {
            Kind::Function { place, .. } => Some(place),
            _ => None,
        });
        places.collect()
    };
    let (places, only) = match hiding {
        Some(places) => (places, true),
        None => (methods(), false),
    };
    (foreign || !places.is_empty()).then(|| LocalCall {
        name: spelled.to_string(),
        places,
        only,
    })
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
            Kind::Import { root, lone: true } if root == head => modules.contains(head),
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
