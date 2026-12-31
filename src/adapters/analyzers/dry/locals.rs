//! The local variables in scope while a body is walked.
//!
//! A bare path is usually a local, and only what no local explains can name a
//! function. Both mistakes cost: a local read as a function hides a dead one, a
//! function read as a local reports one in use. Where the source does not say
//! which it is, neither does the answer.

use std::collections::{HashMap, HashSet};

use syn::{Block, Item, Path, Stmt};

use crate::adapters::shared::item_shape::item_attrs;
use crate::adapters::shared::{cfg_test, macro_tokens, use_tree};

/// The names in scope, innermost last.
#[derive(Default)]
pub(super) struct Locals {
    bound: Vec<Bound>,
    /// Where each name stands in `bound`.
    places: HashMap<String, Vec<usize>>,
}

/// Stands for whatever a `use m::*` brings in: it may shadow any name from
/// outside its block.
const GLOB: &str = "*";

/// The key a type a block declares is bound under, beside the names of
/// values and functions: `type S`, which no name can spell.
const TYPE: &str = "type ";

/// The name of the type `item` declares, if it declares one.
/// Operation: item dispatch.
fn declared_type(item: &Item) -> Option<String> {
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

struct Bound {
    name: String,
    /// Where a function a block declares stands: its line and column.
    at: Option<(usize, usize)>,
    /// Bound under `#[cfg(test)]`: production code after it does not see it.
    test_only: bool,
    names: Named,
}

/// What a name stands for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Named {
    Function,
    /// A local, if the macro or the `cfg` that would bind it does.
    Unclear,
    /// A local, or of another crate: no function of the workspace.
    Local,
}

impl Locals {
    /// Operation: push and index, no own calls.
    pub(super) fn bind(&mut self, name: String, test_only: bool, names: Named) {
        self.bind_at(name, test_only, names, None);
    }

    /// `bind`, for a function a block declares at `at`.
    /// Operation: push and index, no own calls.
    fn bind_at(&mut self, name: String, test_only: bool, names: Named, at: Option<(usize, usize)>) {
        let place = self.bound.len();
        self.places.entry(name.clone()).or_default().push(place);
        self.bound.push(Bound {
            name,
            at,
            test_only,
            names,
        });
    }

    /// Where the function `name` means here stands, if a block declares it:
    /// the nearest binding decides, and anything but a function there, or a
    /// glob import nearer than it, leaves it unknown.
    /// Operation: backwards scan over the name's places, no own calls.
    pub(super) fn function_at(&self, name: &str, in_test: bool) -> Option<(usize, usize)> {
        let glob = self.places.get(GLOB).and_then(|places| places.last());
        let places = self.places.get(name).map_or(&[][..], Vec::as_slice);
        let bound = places.iter().rev().find(|place| {
            let bound = &self.bound[**place];
            !bound.test_only || in_test
        })?;
        let found = &self.bound[*bound];
        // `inner::q` is the body's only while nothing nearer rebinds `inner`
        // (`use crate::x as inner;`).
        let head = name.split_once("::").map(|(head, _)| head);
        let nearer = |key: &str| {
            self.places
                .get(key)
                .and_then(|places| places.last())
                .is_some_and(|place| place > bound)
        };
        let rebound = head.is_some_and(|head| nearer(head) || nearer(&format!("{TYPE}{head}")));
        let shadowed = rebound || glob.is_some_and(|glob| glob > bound);
        (found.names == Named::Function && !shadowed).then_some(found.at)?
    }

    /// What an item declared in a body still sees: the functions and imports
    /// of the blocks around it, none of their variables.
    /// Operation: one filtered copy.
    pub(super) fn items(&self) -> Self {
        let mut items = Self::default();
        // A `Self::q` an inner `impl` shadowed stays shadowed.
        let shadowed = |at: usize, b: &Bound| {
            b.name.starts_with("Self::")
                && self
                    .places
                    .get(&b.name)
                    .and_then(|places| places.last())
                    .is_some_and(|last| *last > at)
        };
        let functions = self.bound.iter().enumerate().filter(|(at, b)| {
            (b.names == Named::Function || b.name.starts_with(TYPE)) && !shadowed(*at, b)
        });
        functions.for_each(|(_, b)| items.bind_at(b.name.clone(), b.test_only, b.names, b.at));
        items
    }

    /// What was bound since `depth` stands under `attrs`. A `cfg` other than
    /// plain `test` is absent from some builds, and there the name is the function's.
    /// Operation: attribute scan + update, own call in the closure.
    pub(super) fn bound_under(&mut self, attrs: &[syn::Attribute], depth: usize) {
        let is_test =
            |attr: &syn::Attribute| attr.parse_args().is_ok_and(|p: Path| p.is_ident("test"));
        let is_unsure = |attr: &syn::Attribute| attr.path().is_ident("cfg") && !is_test(attr);
        if attrs.iter().any(is_unsure) {
            let since = self.bound.iter_mut().skip(depth);
            since.for_each(|bound| bound.names = Named::Unclear);
        }
    }

    /// Whether a block around declares a function whose name stands at `at`.
    /// Operation: scan, no own calls.
    pub(super) fn declares(&self, at: (usize, usize)) -> bool {
        self.bound.iter().any(|b| b.at == Some(at))
    }

    /// The places of the functions the blocks around declare.
    /// Operation: filter over the bindings, no own calls.
    fn known_places(&self) -> HashSet<(usize, usize)> {
        self.bound.iter().filter_map(|b| b.at).collect()
    }

    /// What a module declared in a body sees of its own: its functions as its
    /// code spells them (`q`, `self::q`, `n::q`, `S::q`), each a function of
    /// the body around it, nothing else of that body.
    /// Operation: filter over the module's functions, no own calls.
    pub(super) fn of_module(&self, items: &[Item]) -> Self {
        let known = self.known_places();
        let items: Vec<&Item> = items.iter().collect();
        let mut own = Self::default();
        for (spelling, start) in spelled_functions(&items, "") {
            let at = (start.line, start.column);
            if known.contains(&at) {
                own.bind_at(
                    format!("self::{spelling}"),
                    false,
                    Named::Function,
                    Some(at),
                );
                own.bind_at(spelling, false, Named::Function, Some(at));
            }
        }
        own
    }

    /// The functions of an `impl` declared in a body, as its own code spells
    /// them too: `Self::q`.
    /// Operation: filter over the impl's functions, no own calls.
    pub(super) fn enter_impl(&mut self, node: &syn::ItemImpl) {
        // `Self` is this `impl`'s type now: no outer `impl`'s `Self::q`.
        let outer: Vec<String> = self
            .places
            .iter()
            .filter(|(name, places)| name.starts_with("Self::") && !places.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        outer
            .into_iter()
            .for_each(|name| self.bind(name, false, Named::Local));
        let known = self.known_places();
        let functions = node.items.iter().filter_map(|item| match item {
            syn::ImplItem::Fn(f) => Some(&f.sig.ident),
            _ => None,
        });
        for ident in functions {
            let start = ident.span().start();
            let at = (start.line, start.column);
            if known.contains(&at) {
                let name = syn::ext::IdentExt::unraw(ident);
                self.bind_at(format!("Self::{name}"), false, Named::Function, Some(at));
            }
        }
    }

    /// What `name` stands for here: the nearest binding that is sure decides,
    /// and an unclear one in front of a function leaves it open. So does a
    /// glob import in front of a local.
    /// Operation: backwards scan over the name's places, no own calls.
    pub(super) fn lookup(&self, name: &str, in_test: bool) -> Named {
        let places = |of: &str| self.places.get(of).map_or(&[][..], Vec::as_slice);
        let glob = places(GLOB).last();
        let mut unclear = false;
        for place in places(name).iter().rev() {
            let bound = &self.bound[*place];
            if bound.test_only && !in_test {
                continue;
            }
            match bound.names {
                Named::Local if glob < Some(place) => return Named::Local,
                Named::Local | Named::Unclear => unclear = true,
                Named::Function => break,
            }
        }
        if unclear {
            Named::Unclear
        } else {
            Named::Function
        }
    }

    /// The functions and imports of a block are in scope in all of it, in
    /// front of any local from outside.
    /// Operation: item dispatch, own calls in closures.
    pub(super) fn enter_block(&mut self, block: &Block) {
        let imported = |node: &syn::ItemUse| {
            let leaves = use_tree::leaves(&node.tree);
            let renamed = leaves.renames.into_iter().map(|(alias, _)| alias);
            let members = leaves.members.into_iter().map(|(member, _)| member);
            let globs = leaves.globs.into_iter().map(|_| GLOB.to_string());
            renamed.chain(members).chain(globs).collect()
        };
        let places = block_functions(block);
        // What a `#[cfg(test)]` item declares is there in a test build only.
        let test_items: Vec<&Item> = block
            .stmts
            .iter()
            .filter_map(|stmt| match stmt {
                Stmt::Item(item) if cfg_test::has_cfg_test(item_attrs(item)) => Some(item),
                _ => None,
            })
            .collect();
        let test_only: HashSet<(usize, usize)> = spelled_functions(&test_items, "")
            .into_iter()
            .map(|(_, start)| (start.line, start.column))
            .collect();
        let only_tests = |at: &Option<(usize, usize)>| at.is_some_and(|at| test_only.contains(&at));
        // A type the block declares is another type than an outer one of
        // its name: `S::q` is no outer `S`'s any more.
        let types = block.stmts.iter().filter_map(|stmt| match stmt {
            Stmt::Item(item) => declared_type(item),
            _ => None,
        });
        types.for_each(|name| self.bind_at(format!("{TYPE}{name}"), false, Named::Local, None));
        // A module's or a type's function, as the block spells it.
        let through = places
            .iter()
            .filter(|(spelling, _)| spelling.contains("::"));
        through.for_each(|(spelling, at)| {
            self.bind_at(spelling.clone(), only_tests(at), Named::Function, *at)
        });
        for stmt in &block.stmts {
            let (names, at): (Vec<String>, _) = match stmt {
                Stmt::Item(Item::Fn(node)) => {
                    let name = syn::ext::IdentExt::unraw(&node.sig.ident).to_string();
                    let at = places.get(&name).copied().flatten();
                    (vec![name], at)
                }
                Stmt::Item(Item::Use(node)) => (imported(node), None),
                _ => continue,
            };
            let tests = only_tests(&at);
            let mut add = |name| self.bind_at(name, tests, Named::Function, at);
            names.into_iter().for_each(&mut add);
        }
    }

    /// A macro in statement position may bind any name it is given:
    /// `tokio::pin! { let stream = open(); }`, `bind!(work)`.
    /// Operation: bulk bind of what is not bound yet, own calls in closures.
    pub(super) fn after_macro(&mut self, node: &syn::Macro, in_test: bool) {
        let given: HashSet<String> = macro_tokens::all_idents(&node.tokens).collect();
        let called: HashSet<String> = macro_tokens::idents_in_call_position(&node.tokens).collect();
        given.difference(&called).for_each(|name| {
            if self.lookup(name, in_test) == Named::Function {
                self.bind(name.clone(), in_test, Named::Unclear);
            }
        });
    }

    /// Where the current scope ends on the stack.
    /// Operation: length, no own calls.
    pub(super) fn depth(&self) -> usize {
        self.bound.len()
    }

    /// Forget what was bound since `depth`.
    /// Operation: drain and un-index, no own calls.
    pub(super) fn leave(&mut self, depth: usize) {
        for bound in self.bound.drain(depth..) {
            if let Some(places) = self.places.get_mut(&bound.name) {
                places.pop();
            }
        }
    }
}

/// The functions `block` declares, by name, with the line and column of the
/// name, or `None` for a name declared twice: variants under different `cfg`s,
/// either of which a call may mean.
/// Operation: one fold over the statements.
pub(super) fn block_functions(block: &Block) -> HashMap<String, Option<(usize, usize)>> {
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
fn spelled_functions(items: &[&Item], prefix: &str) -> Vec<(String, proc_macro2::LineColumn)> {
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

/// The parameters a test framework fills by name: `#[rstest] fn t(store: Db)`
/// runs the fixture `store`. Empty for any other function.
/// Operation: attribute check + parameter names, own call in the closure.
pub(super) fn injected_fixtures(node: &syn::ItemFn) -> Vec<String> {
    let is_fixture = |attr: &syn::Attribute| {
        let name = attr.path().segments.last();
        name.is_some_and(|segment| segment.ident == "fixture")
    };
    let injected = cfg_test::has_test_attr(&node.attrs) || node.attrs.iter().any(is_fixture);
    let params = node.sig.inputs.iter().filter_map(|arg| match arg {
        syn::FnArg::Typed(param) => match &*param.pat {
            syn::Pat::Ident(pat) => Some(syn::ext::IdentExt::unraw(&pat.ident).to_string()),
            _ => None,
        },
        syn::FnArg::Receiver(_) => None,
    });
    params.filter(|_| injected).collect()
}
