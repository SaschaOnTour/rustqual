//! The names `include!` goes by, anywhere in the workspace: its own, every
//! name a `use` gives what has one of them as its last segment (`use
//! std::include as load`, a chain of them, a re-export), and every macro of
//! the workspace whose body invokes one. Bare names, not scopes: a name too
//! many only keeps a file's test code from being judged, and which macro a
//! name means where it stands is a resolver's question.

use std::collections::HashSet;

use syn::ext::IdentExt;
use syn::visit::Visit;

/// What the whole workspace says about `include!`'s names.
#[derive(Default)]
pub(super) struct Includes {
    names: HashSet<String>,
}

/// The name `include!` has in the prelude.
const INCLUDE: &str = "include";

impl Includes {
    /// The names over all files, to a fixpoint: a `use` whose path ends in
    /// one gives one, a macro whose body invokes one is one.
    /// Operation: fixpoint over the collected uses and macros.
    pub(super) fn of(files: &[&syn::File]) -> Self {
        let mut found = Found::default();
        files.iter().for_each(|file| found.visit_file(file));
        let mut names = HashSet::from([INCLUDE.to_string()]);
        loop {
            let before = names.len();
            let bound = found.uses.iter().filter(|(_, path)| {
                let last = path.last();
                last.is_some_and(|last| names.contains(last))
            });
            let bound: Vec<String> = bound.map(|(name, _)| name.clone()).collect();
            let writing = found
                .macros
                .iter()
                .filter(|(_, body)| invokes(body, &|name| names.contains(name)));
            let writing: Vec<String> = writing.map(|(name, _)| name.clone()).collect();
            names.extend(bound.into_iter().chain(writing));
            if names.len() == before {
                return Self { names };
            }
        }
    }

    /// Whether a macro path names `include!`: by its last segment.
    /// Operation: lookup.
    pub(super) fn is_include(&self, path: &syn::Path) -> bool {
        let last = path.segments.last();
        last.is_some_and(|last| self.names.contains(&last.ident.unraw().to_string()))
    }

    /// Whether tokens invoke `include!` under one of its names, at any depth.
    /// Operation: delegation with the name test.
    pub(super) fn holds_include(&self, tokens: &proc_macro2::TokenStream) -> bool {
        invokes(tokens, &|name| self.names.contains(name))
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
/// before a `!` and the group (or metavariable) it is handed.
/// Operation: token walk over a stack.
fn invokes(tokens: &proc_macro2::TokenStream, is_name: &dyn Fn(&str) -> bool) -> bool {
    use proc_macro2::TokenTree;
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (at, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Ident(name) => {
                    let bang = trees.get(at + 1);
                    let bang = matches!(bang, Some(TokenTree::Punct(p)) if p.as_char() == '!');
                    // `include!(..)` or, in a macro body, `include! $args`;
                    // not `include != 0`.
                    let handed = match trees.get(at + 2) {
                        Some(TokenTree::Group(_)) => true,
                        Some(TokenTree::Punct(p)) => p.as_char() == '$',
                        _ => false,
                    };
                    let bang = bang && handed;
                    if bang && is_name(&name.unraw().to_string()) {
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
