//! Components a macro's markup renders in snake case (dioxus's
//! `child_component { .. }`), told by their spelling and their place.

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use syn::ext::IdentExt;

/// Names that may render a component in snake case: a name holding an
/// underscore before `{…}`, where an element of markup starts (dioxus
/// renders `child_component { .. }`, and no element is spelled so). Another
/// macro's syntax looks alike (`diesel::table! { user_roles { .. } }`), so a
/// possible use at most. A field or a variant before braces
/// (`if !this.limit_x {`, `Self::reserve_x { n }`) starts no element.
/// Operation: token scan, own calls in the guard.
pub fn snake_renders(tokens: &TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (i, tt) in trees.iter().enumerate() {
            match tt {
                TokenTree::Ident(id)
                    if is_snake_render(id, trees.get(i + 1)) && starts_element(&trees, i) =>
                {
                    out.push(id.unraw().to_string());
                }
                TokenTree::Group(g) => stack.push(g.stream()),
                _ => {}
            }
        }
    }
    out
}

/// Whether `id` followed by `next` reads as `snake_name { .. }`.
/// Operation: delimiter + spelling predicate, no own calls.
fn is_snake_render(id: &proc_macro2::Ident, next: Option<&TokenTree>) -> bool {
    let braces = matches!(next, Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace);
    braces && id.unraw().to_string().trim_start_matches('_').contains('_')
}

/// Whether the name at `at`, or the module path it ends (`ui::child {}`),
/// stands where an element of markup starts: first in its group, or after a
/// `,`, a `;`, the `>` of `=>`, a text, a group (the element or the value
/// before it) or a name that is no keyword (`class: my_class child {}`: dioxus
/// needs no comma after an attribute). A path through a type
/// (`Kind::variant {}`) names a variant.
/// Operation: one look back, own call in the guard.
fn starts_element(trees: &[TokenTree], at: usize) -> bool {
    let Some(at) = path_start(trees, at) else {
        return false;
    };
    let before = at.checked_sub(1).and_then(|i| trees.get(i));
    let arrow = || {
        let first = at.checked_sub(2).and_then(|i| trees.get(i));
        matches!(first, Some(TokenTree::Punct(p)) if p.as_char() == '=')
    };
    match before {
        None | Some(TokenTree::Literal(_) | TokenTree::Group(_)) => true,
        Some(TokenTree::Punct(p)) if p.as_char() == '>' => arrow(),
        Some(TokenTree::Punct(p)) => matches!(p.as_char(), ',' | ';'),
        Some(TokenTree::Ident(id)) => syn::parse2::<syn::Ident>(id.to_token_stream()).is_ok(),
    }
}

/// The tokens of a segment in front of a name: itself and the two colons.
const SEGMENT: usize = 3;

/// Where the module path that ends at `at` starts; `None` for a path
/// through a type or `Self`, whose last segment is no function.
/// Operation: walk back over `segment ::`, no own calls.
fn path_start(trees: &[TokenTree], mut at: usize) -> Option<usize> {
    let colon = |i: usize| matches!(&trees[i], TokenTree::Punct(p) if p.as_char() == ':');
    while at >= SEGMENT && colon(at - 1) && colon(at - 2) {
        let TokenTree::Ident(segment) = &trees[at - SEGMENT] else {
            return Some(at);
        };
        let name = segment.unraw().to_string();
        if name.starts_with(|c: char| c.is_uppercase()) {
            return None;
        }
        at -= SEGMENT;
    }
    Some(at)
}
