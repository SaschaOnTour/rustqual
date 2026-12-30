//! The functions a block declares, as a call in that block can spell them.
//! A call that sees one is resolved by where it stands: a local `fn b` hides
//! every other `b` there, and is seen nowhere else (#76, #89 R3-04).

use crate::adapters::shared::cfg_test::has_cfg_test;
use crate::adapters::shared::item_shape::item_attrs;
use syn::ext::IdentExt;

/// A name a block, a module or a file brings into scope: a function it
/// declares, how a call spells it and where its name stands, or a name a
/// `use` brings in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalFn {
    pub(super) spelling: String,
    pub(super) kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    /// Declared at this place. A local `fn b` hides any other `b`, and
    /// `S::b` of a local `impl S` any other `S::b`; a method call `.b()` may
    /// be another type's.
    Function { place: (usize, usize), hides: bool },
    /// An `extern` function declared here: it hides any other of its name,
    /// and nothing analysed answers a call of it.
    Foreign,
    /// Brought in by a `use` whose path starts at `root` (`::name` for a
    /// leading colon) and names `path` (`crate::m::a` for `use crate::m::a`
    /// and for `use crate::m::a as b`): it hides a function of its name
    /// declared further out.
    Import {
        root: String,
        lone: bool,
        path: Vec<String>,
    },
    /// A glob `use` whose path starts at `root`: it may bring in any name.
    Glob { root: String },
    /// A module declared here (`mod m;`, `mod m {}`): a path starting at its
    /// name goes through the workspace.
    Module,
    /// A value bound here by name: a parameter, a `let`, a closure's
    /// parameter (`value_bindings`). A call of it calls the value.
    Value,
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
    // IOSP judges what production runs: a `#[cfg(test)]` item is not there.
    let production = |item: &&syn::Item| !has_cfg_test(item_attrs(item));
    let modules = modules_among(items.clone().filter(production));
    items
        .filter(production)
        .flat_map(|item| match item {
            syn::Item::Fn(f) => vec![local_fn(
                f.sig.ident.unraw().to_string(),
                &f.sig.ident,
                true,
            )],
            syn::Item::Impl(i) => of_impl(i),
            syn::Item::Mod(m) => of_mod(m),
            syn::Item::Use(u) => of_use(u),
            syn::Item::ForeignMod(m) => foreign_functions(m),
            _ => Vec::new(),
        })
        .chain(modules)
        .collect()
}

/// The names the `use`s among `items` import, and the modules they declare
/// (a `#[cfg(test)] use` imports nothing: IOSP judges what production runs):
/// what a file or a module outside any body brings into scope beside the
/// functions everyone can spell.
/// Operation: filter + flat map, own calls in closures.
pub(crate) fn imported_among(items: &[syn::Item]) -> Vec<LocalFn> {
    let of_use = |u: &syn::ItemUse| imported_by(u);
    let uses = items.iter().filter_map(|item| match item {
        syn::Item::Use(u) if !has_cfg_test(&u.attrs) => Some(u),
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
            spelling: f.sig.ident.unraw().to_string(),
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
            spelling: m.ident.unraw().to_string(),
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
    let mut stack = vec![(&node.tree, None::<String>, None::<String>, Vec::new())];
    while let Some((tree, root, parent, prefix)) = stack.pop() {
        let import = |name: &syn::Ident, root: &Option<String>| {
            let itself = name == "self";
            let named = match (itself, &parent) {
                (true, Some(parent)) => parent.clone(),
                _ => name.unraw().to_string(),
            };
            let lone = root.is_none();
            let root = root.clone().unwrap_or_else(|| format!("{colon}{named}"));
            let mut path: Vec<String> = prefix.clone();
            if !itself {
                path.push(name.unraw().to_string());
            }
            if let Some(first) = path.first_mut() {
                *first = format!("{colon}{first}");
            }
            LocalFn {
                spelling: named,
                kind: Kind::Import { root, lone, path },
            }
        };
        match tree {
            syn::UseTree::Path(p) => {
                let root = root.or_else(|| Some(format!("{colon}{}", p.ident)));
                let mut deeper = prefix.clone();
                deeper.push(p.ident.unraw().to_string());
                stack.push((&p.tree, root, Some(p.ident.unraw().to_string()), deeper));
            }
            syn::UseTree::Name(n) => out.push(import(&n.ident, &root)),
            syn::UseTree::Rename(r) => {
                let mut renamed = import(&r.ident, &root);
                renamed.spelling = r.rename.unraw().to_string();
                out.push(renamed);
            }
            syn::UseTree::Glob(_) => out.push(LocalFn {
                spelling: String::new(),
                kind: Kind::Glob {
                    root: root.clone().unwrap_or_default(),
                },
            }),
            syn::UseTree::Group(g) => {
                let each = g
                    .items
                    .iter()
                    .map(|t| (t, root.clone(), parent.clone(), prefix.clone()));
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
    let Some(own) = own
        .path
        .segments
        .last()
        .map(|s| s.ident.unraw().to_string())
    else {
        return Vec::new();
    };
    let functions = block.items.iter().filter_map(|item| match item {
        syn::ImplItem::Fn(f) => Some(&f.sig),
        _ => None,
    });
    functions
        .flat_map(|f| {
            let typed = one(format!("{own}::{}", f.ident.unraw()), &f.ident, true);
            let method = f
                .receiver()
                .map(|_| one(format!(".{}()", f.ident.unraw()), &f.ident, false));
            std::iter::once(typed).chain(method)
        })
        .collect()
}

/// `m::b` for each function of an inline `mod m`, `m::n::b` for one of a
/// module inside it, `m::S::b` for one of an `impl S` there.
/// Operation: one pass over the items, recursion on inner modules.
// qual:recursive
fn mod_functions(module: &syn::ItemMod) -> Vec<LocalFn> {
    let prefix = module.ident.unraw().to_string();
    let in_module = |f: LocalFn| LocalFn {
        spelling: format!("{prefix}::{}", f.spelling),
        ..f
    };
    let items = module.content.iter().flat_map(|(_, items)| items);
    items
        .flat_map(|item| match item {
            syn::Item::Fn(f) => vec![local_fn(
                f.sig.ident.unraw().to_string(),
                &f.sig.ident,
                true,
            )],
            syn::Item::Impl(i) => impl_functions(i)
                .into_iter()
                .filter(|f| !f.spelling.starts_with('.'))
                .collect(),
            syn::Item::Mod(m) => mod_functions(m),
            _ => Vec::new(),
        })
        .map(in_module)
        .collect()
}
