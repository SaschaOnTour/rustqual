//! Which items declared in a test body the test can run: those it names.
//!
//! A local function runs if the test calls it, hands it to a macro or calls
//! it from another local function it runs; a local type's `impl` runs if the
//! test names the type (a `Drop` needs no call). An item nothing names runs
//! never, so what it asserts is not the test's.

use std::collections::HashSet;

use syn::visit::Visit;

use crate::adapters::shared::macro_tokens::all_idents;

/// The names the test body mentions outside its items, plus those the items
/// it so reaches mention, to a fixpoint.
/// Operation: fixpoint over the local items, own calls in closures.
pub(super) fn reached_names(body: &syn::Block) -> HashSet<String> {
    let mention = |visit: &dyn Fn(&mut Mentions)| {
        let mut m = Mentions::default();
        visit(&mut m);
        m.names
    };
    let mut reached = mention(&|m| m.visit_block(body));
    let mut items = LocalItems::default();
    items.visit_block(body);
    let mut pending: Vec<&syn::Item> = items.found;
    loop {
        let (ready, rest): (Vec<&syn::Item>, Vec<&syn::Item>) = pending
            .into_iter()
            .partition(|item| item_name(item).is_some_and(|n| reached.contains(&n)));
        if ready.is_empty() {
            return reached;
        }
        ready.iter().for_each(|item| {
            reached.extend(mention(&|m| syn::visit::visit_item(m, item)));
        });
        pending = rest;
    }
}

/// The name an item is reached by: a function's, trait's or module's own,
/// an `impl`'s type. `None` for what is part of the body around it (a
/// `const`, a `static`) or declares nothing that runs.
/// Operation: match on the item kind.
pub(super) fn item_name(item: &syn::Item) -> Option<String> {
    match item {
        syn::Item::Fn(f) => Some(f.sig.ident.to_string()),
        syn::Item::Trait(t) => Some(t.ident.to_string()),
        syn::Item::Mod(m) => Some(m.ident.to_string()),
        syn::Item::Impl(i) => match &*i.self_ty {
            syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Every identifier a node mentions, macro tokens included, nested items
/// left out.
#[derive(Default)]
struct Mentions {
    names: HashSet<String>,
}

impl<'ast> Visit<'ast> for Mentions {
    fn visit_item(&mut self, _: &'ast syn::Item) {}

    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        self.names.insert(ident.to_string());
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.names.extend(all_idents(&mac.tokens));
        syn::visit::visit_macro(self, mac);
    }
}

/// The items declared in a body, at any depth.
#[derive(Default)]
struct LocalItems<'ast> {
    found: Vec<&'ast syn::Item>,
}

impl<'ast> Visit<'ast> for LocalItems<'ast> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        self.found.push(item);
        syn::visit::visit_item(self, item);
    }
}
