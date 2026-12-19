//! What a macro's input declares, read from its tokens.

use proc_macro2::{TokenStream, TokenTree};

/// The names a macro's input declares the way Rust does, with `static`, `static
/// ref`, `const` or `fn` in front.
/// Operation: token scan over the groups, own calls in closures.
pub(crate) fn declared_names(tokens: &TokenStream) -> Vec<String> {
    let declared_in = |trees: &[TokenTree]| -> Vec<String> {
        let names = (0..trees.len()).filter_map(|at| name_declared_at(trees, at));
        names.collect()
    };
    let mut out = Vec::new();
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        out.extend(declared_in(&trees));
        stack.extend(trees.into_iter().filter_map(|tree| match tree {
            TokenTree::Group(group) => Some(group.stream()),
            _ => None,
        }));
    }
    out
}

/// The name at `at` if it is declared there. Neither `&'static str` nor
/// `*const T` declares one, nor does a `ref` or `mut` without a `static`.
/// Operation: lookback, no own calls.
fn name_declared_at(trees: &[TokenTree], at: usize) -> Option<String> {
    const DECLARING: [&str; 3] = ["static", "const", "fn"];
    const BETWEEN: [&str; 2] = ["ref", "mut"];
    let word = |tree: &TokenTree| match tree {
        TokenTree::Ident(word) => Some(word.to_string()),
        _ => None,
    };
    let is_one_of = |tree: &TokenTree, words: &[&str]| {
        word(tree).is_some_and(|word| words.contains(&word.as_str()))
    };
    let name = word(&trees[at])?;
    let mut before = trees[..at].iter().rev();
    let keyword = before.find(|tree| !is_one_of(tree, &BETWEEN))?;
    let marked =
        |tree: &TokenTree| matches!(tree, TokenTree::Punct(p) if "'*".contains(p.as_char()));
    let declares = is_one_of(keyword, &DECLARING) && !before.next().is_some_and(marked);
    let is_keyword = is_one_of(&trees[at], &DECLARING) || is_one_of(&trees[at], &BETWEEN);
    (declares && !is_keyword).then_some(name)
}
