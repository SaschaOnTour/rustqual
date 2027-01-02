//! The items a block or a module declares, as its code spells them.

use std::collections::HashMap;

use syn::{Block, Item, Stmt};

/// The name of the type `item` declares, if it declares one.
/// Operation: item dispatch.
pub(super) fn declared_type(item: &Item) -> Option<String> {
    let ident = match item {
        Item::Struct(node) => &node.ident,
        Item::Enum(node) => &node.ident,
        Item::Union(node) => &node.ident,
        Item::Type(node) => &node.ident,
        Item::Trait(node) => &node.ident,
        _ => return None,
    };
    Some(syn::ext::IdentExt::unraw(ident).to_string())
}

/// The functions `block` declares, by name, with the line and column of the
/// name, or `None` for a name declared twice: variants under different `cfg`s,
/// either of which a call may mean.
/// Operation: one fold over the statements.
pub(in crate::adapters::analyzers::dry) fn block_functions(
    block: &Block,
) -> HashMap<String, Option<(usize, usize)>> {
    let mut places = HashMap::new();
    let items = block.stmts.iter().filter_map(|stmt| match stmt {
        Stmt::Item(item) => Some(item),
        _ => None,
    });
    for (spelling, start) in spelled_functions(&items.collect::<Vec<_>>(), "") {
        let place = Some((start.line, start.column));
        let entry = places.entry(spelling);
        entry.and_modify(|at| *at = None).or_insert(place);
    }
    places
}

/// The functions `items` declare, each as a call there spells it, behind
/// `prefix`: `q` for `fn q`, `inner::q` for one of `mod inner`, `S::q` for
/// one of an inherent `impl S`, with where its name starts.
/// Operation: item dispatch, recursion on inline modules.
// qual:recursive
pub(super) fn spelled_functions(
    items: &[&Item],
    prefix: &str,
) -> Vec<(String, proc_macro2::LineColumn)> {
    use syn::ext::IdentExt;
    let spelled = |ident: &syn::Ident| (format!("{prefix}{}", ident.unraw()), ident.span().start());
    let mut found = Vec::new();
    for item in items {
        match *item {
            Item::Fn(node) => found.push(spelled(&node.sig.ident)),
            Item::Mod(node) => {
                let inner = format!("{prefix}{}::", node.ident.unraw());
                let content: Vec<&Item> =
                    node.content.iter().flat_map(|(_, items)| items).collect();
                found.extend(spelled_functions(&content, &inner));
            }
            // A trait's function in a body is outranked by an inherent one
            // of the type: `S::q` may mean either.
            Item::Impl(node) if node.trait_.is_none() => {
                let syn::Type::Path(own) = &*node.self_ty else {
                    continue;
                };
                // `impl crate::a::S` may not be the `S` the block names.
                if own.qself.is_some() || own.path.leading_colon.is_some() {
                    continue;
                }
                let [own] = own.path.segments.iter().collect::<Vec<_>>()[..] else {
                    continue;
                };
                // `impl S<u8>`: `S::q` may name another `impl`'s `q`.
                if !own.arguments.is_none() {
                    continue;
                }
                let functions = node.items.iter().filter_map(|item| match item {
                    syn::ImplItem::Fn(f) => Some(&f.sig.ident),
                    _ => None,
                });
                let typed = |f: &syn::Ident| {
                    (
                        format!("{prefix}{}::{}", own.ident.unraw(), f.unraw()),
                        f.span().start(),
                    )
                };
                found.extend(functions.map(typed));
            }
            _ => {}
        }
    }
    found
}
