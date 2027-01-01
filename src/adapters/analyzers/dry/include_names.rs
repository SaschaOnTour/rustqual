//! The names `include!` goes by, where each holds: its own, a `use … as`
//! of it in the module or block where that stands, a chain of them, a
//! re-export named by a path (`crate::load!`), and a macro of the workspace
//! that writes one. A `macro_rules!` in textual scope comes first: a bare
//! name it defines is that macro, whatever a `use` of that name says.

use std::collections::{HashMap, HashSet};

use syn::ext::IdentExt;
use syn::visit::Visit;

/// What the whole workspace says about `include!`'s names.
#[derive(Default)]
pub(super) struct Includes {
    /// Every name a `use` anywhere gives it: what a path `a::x!` may mean.
    exports: HashSet<String>,
    /// The workspace's own macros that write an `include!`.
    writers: HashSet<String>,
}

/// The name `include!` has in the prelude.
const INCLUDE: &str = "include";

impl Includes {
    /// The names over all files, to a fixpoint: a `use` of a name that is
    /// one is one, a macro whose body invokes one writes one.
    /// Operation: fixpoint over the collected uses and macros.
    pub(super) fn of(files: &[&syn::File]) -> Self {
        let mut found = Found::default();
        files.iter().for_each(|file| found.visit_file(file));
        let mut includes = Self::default();
        loop {
            let before = (includes.exports.len(), includes.writers.len());
            let known: HashSet<String> =
                includes.exports.union(&includes.writers).cloned().collect();
            let bound = found
                .uses
                .iter()
                .filter(|(_, path)| includes.names(path, &known));
            let bound: Vec<String> = bound.map(|(name, _)| name.clone()).collect();
            includes.exports.extend(bound);
            let writing = found.macros.iter().filter(|(_, body)| {
                invokes(body, &|name, qualified| {
                    name == INCLUDE
                        || known.contains(name)
                        || qualified && includes.exports.contains(name)
                })
            });
            let writing: Vec<String> = writing.map(|(name, _)| name.clone()).collect();
            includes.writers.extend(writing);
            if (includes.exports.len(), includes.writers.len()) == before {
                return includes;
            }
        }
    }

    /// Whether the path of a `use` names `include!`, a single segment among
    /// `bound` (the names in scope there), a longer one through the standard
    /// library or a re-export.
    /// Operation: path shape.
    fn names(&self, path: &[String], bound: &HashSet<String>) -> bool {
        match path {
            [single] => single == INCLUDE || bound.contains(single),
            [root, .., last] => {
                let through_std = (root == "std" || root == "core") && last == INCLUDE;
                through_std || self.exports.contains(last) || self.writers.contains(last)
            }
            [] => false,
        }
    }
}

/// The `use`s and `macro_rules!` of the workspace.
#[derive(Default)]
struct Found {
    /// Each name a `use` binds, with the path it binds it to.
    uses: Vec<(String, Vec<String>)>,
    /// Each `macro_rules!`, with its body.
    macros: Vec<(String, proc_macro2::TokenStream)>,
}

impl<'ast> Visit<'ast> for Found {
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.uses.extend(bindings(&node.tree));
    }

    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        if let Some(name) = &node.ident {
            self.macros
                .push((name.unraw().to_string(), node.mac.tokens.clone()));
        }
    }
}

/// Each name a `use` tree binds, with its path: `use a::b as c` gives
/// (`c`, `[a, b]`), `use a::b` (`b`, `[a, b]`).
/// Operation: tree walk over a stack.
fn bindings(tree: &syn::UseTree) -> Vec<(String, Vec<String>)> {
    let mut found = Vec::new();
    let mut stack = vec![(tree, Vec::new())];
    while let Some((tree, mut prefix)) = stack.pop() {
        match tree {
            syn::UseTree::Path(node) => {
                prefix.push(node.ident.unraw().to_string());
                stack.push((&node.tree, prefix));
            }
            syn::UseTree::Name(node) => {
                let name = node.ident.unraw().to_string();
                prefix.push(name.clone());
                found.push((name, prefix));
            }
            syn::UseTree::Rename(node) => {
                prefix.push(node.ident.unraw().to_string());
                found.push((node.rename.unraw().to_string(), prefix));
            }
            syn::UseTree::Group(node) => {
                node.items
                    .iter()
                    .for_each(|item| stack.push((item, prefix.clone())));
            }
            syn::UseTree::Glob(_) => {}
        }
    }
    found
}

/// Whether tokens invoke a macro `is_name` accepts, at any depth: the name
/// before a `!`, and whether a `::` stands in front of it.
/// Operation: token walk over a stack.
pub(super) fn invokes(
    tokens: &proc_macro2::TokenStream,
    is_name: &dyn Fn(&str, bool) -> bool,
) -> bool {
    use proc_macro2::TokenTree;
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (at, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Ident(name) => {
                    let bang = trees.get(at + 1);
                    let bang = matches!(bang, Some(TokenTree::Punct(p)) if p.as_char() == '!');
                    let qualified = at > 0
                        && matches!(&trees[at - 1], TokenTree::Punct(p) if p.as_char() == ':');
                    if bang && is_name(&name.unraw().to_string(), qualified) {
                        return true;
                    }
                }
                TokenTree::Group(group) => stack.push(group.stream()),
                _ => {}
            }
        }
    }
    false
}

/// The scopes around the code a walk is in, innermost last.
pub(super) struct IncludeScopes<'a> {
    includes: &'a Includes,
    scopes: Vec<Scope>,
}

struct Scope {
    /// A module ends what its `use`s bind; a block does not.
    module: bool,
    /// The names its `use`s give `include!`.
    uses: HashSet<String>,
    /// The `macro_rules!` defined so far, whether each writes an `include!`.
    macros: HashMap<String, bool>,
}

impl<'a> IncludeScopes<'a> {
    /// Operation: construction.
    pub(super) fn new(includes: &'a Includes) -> Self {
        Self {
            includes,
            scopes: Vec::new(),
        }
    }

    /// Enter a file or a module with these items: it sees none of the
    /// `use`s around it.
    /// Operation: one scope pushed, own call for the names.
    pub(super) fn enter_module(&mut self, items: &[syn::Item]) {
        let uses = items.iter().filter_map(|item| match item {
            syn::Item::Use(node) => Some(node),
            _ => None,
        });
        let uses = self.bound_by(uses.collect(), HashSet::new());
        self.scopes.push(Scope {
            module: true,
            uses,
            macros: HashMap::new(),
        });
    }

    /// Enter a block: it sees the `use`s of the scopes around it up to the
    /// nearest module.
    /// Operation: one scope pushed, own calls for the names.
    pub(super) fn enter_block(&mut self, block: &syn::Block) {
        let uses = block.stmts.iter().filter_map(|stmt| match stmt {
            syn::Stmt::Item(syn::Item::Use(node)) => Some(node),
            _ => None,
        });
        let outer = self.visible_uses();
        let uses = self.bound_by(uses.collect(), outer);
        self.scopes.push(Scope {
            module: false,
            uses,
            macros: HashMap::new(),
        });
    }

    /// Leave the innermost scope. What a `#[macro_use]` module defines stays
    /// in textual scope after it.
    /// Operation: pop, merge.
    pub(super) fn leave(&mut self, macro_use: bool) {
        let left = self.scopes.pop();
        let outer = self.scopes.last_mut();
        if let (Some(left), Some(outer), true) = (left, outer, macro_use) {
            outer.macros.extend(left.macros);
        }
    }

    /// A `macro_rules! name` from here on in textual scope.
    /// Operation: one insert.
    pub(super) fn define(&mut self, name: String) {
        let writes = self.includes.writers.contains(&name);
        if let Some(scope) = self.scopes.last_mut() {
            scope.macros.insert(name, writes);
        }
    }

    /// Whether a macro path names `include!` here.
    /// Operation: path shape, own call for a bare name.
    pub(super) fn is_include(&self, path: &syn::Path) -> bool {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|s| s.ident.unraw().to_string())
            .collect();
        match segments.as_slice() {
            [name] => self.is_bare_include(name),
            segments => self.includes.names(segments, &HashSet::new()),
        }
    }

    /// Whether tokens invoke `include!` under one of its names here.
    /// Operation: delegation with the name test.
    pub(super) fn holds_include(&self, tokens: &proc_macro2::TokenStream) -> bool {
        invokes(tokens, &|name, qualified| match qualified {
            true => self.includes.exports.contains(name) || self.includes.writers.contains(name),
            false => self.is_bare_include(name),
        })
    }

    /// A bare name: the `macro_rules!` in textual scope first, then the
    /// `use`s up to the nearest module, then the prelude and the workspace's
    /// own macros that write one (`#[macro_export]`, `#[macro_use]`).
    /// Operation: two scans over the scopes.
    fn is_bare_include(&self, name: &str) -> bool {
        let defined = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| scope.macros.get(name));
        if let Some(writes) = defined {
            return *writes;
        }
        self.visible_uses().contains(name)
            || name == INCLUDE
            || self.includes.writers.contains(name)
    }

    /// The names the `use`s give `include!` here, up to the nearest module.
    /// Operation: scan over the scopes.
    fn visible_uses(&self) -> HashSet<String> {
        let mut visible = HashSet::new();
        for scope in self.scopes.iter().rev() {
            visible.extend(scope.uses.iter().cloned());
            if scope.module {
                break;
            }
        }
        visible
    }

    /// The names `uses` give `include!`, to a fixpoint among themselves, a
    /// single segment read among those and `outer`. A glob (`use super::*`)
    /// may bring any name a `use` of the workspace gives it.
    /// Operation: fixpoint over the bindings.
    fn bound_by(&self, uses: Vec<&syn::ItemUse>, outer: HashSet<String>) -> HashSet<String> {
        let all: Vec<(String, Vec<String>)> =
            uses.iter().flat_map(|node| bindings(&node.tree)).collect();
        let mut bound = outer.clone();
        if uses.iter().any(|node| has_glob(&node.tree)) {
            bound.extend(self.includes.exports.iter().cloned());
        }
        loop {
            let before = bound.len();
            let found = all
                .iter()
                .filter(|(_, path)| self.includes.names(path, &bound));
            let found: Vec<String> = found.map(|(name, _)| name.clone()).collect();
            bound.extend(found);
            if bound.len() == before {
                return bound.difference(&outer).cloned().collect();
            }
        }
    }
}

/// Whether a `use` tree holds a glob.
/// Operation: tree walk over a stack.
fn has_glob(tree: &syn::UseTree) -> bool {
    let mut stack = vec![tree];
    while let Some(tree) = stack.pop() {
        match tree {
            syn::UseTree::Path(node) => stack.push(&node.tree),
            syn::UseTree::Group(node) => stack.extend(node.items.iter()),
            syn::UseTree::Glob(_) => return true,
            syn::UseTree::Name(_) | syn::UseTree::Rename(_) => {}
        }
    }
    false
}
