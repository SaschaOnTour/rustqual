//! Rust expressions inside a macro's own syntax: the `work` of
//! `phf_map! { "a" => work }`.

use proc_macro2::{Punct, Spacing, TokenStream, TokenTree};

/// A run of tokens between two separators.
#[derive(Default)]
struct Piece {
    trees: Vec<TokenTree>,
    /// It follows `=` or `=>`, so it starts with a value.
    is_value: bool,
    /// It precedes `:` or `=`, so it ends with a label: a key, a type or what
    /// is bound.
    has_label: bool,
}

/// Cut unfamiliar syntax at its separators and keep every piece that reads as
/// an expression; look inside the groups of those that do not.
/// Operation: worklist over the groups, own calls hidden in closures.
pub(super) fn readable_pieces(tokens: &TokenStream) -> Vec<syn::Expr> {
    let cut = |group| cut_at_separators(group);
    let read = |piece| read_piece(piece);
    let mut groups = vec![tokens.clone()];
    let mut exprs = Vec::new();
    while let Some(group) = groups.pop() {
        for piece in cut(group) {
            let (expr, unread) = read(piece);
            exprs.extend(expr);
            groups.extend(unread.into_iter().filter_map(|tree| match tree {
                TokenTree::Group(inner) => Some(inner.stream()),
                _ => None,
            }));
        }
    }
    exprs
}

/// The expression a piece holds, and the tokens that are not part of it. Not
/// everyone separates a value from the next label — `select!` arms with a
/// block, markup attributes — so a value is then read as its first token.
/// Operation: parse attempts in order, no own calls.
fn read_piece(piece: Piece) -> (Option<syn::Expr>, Vec<TokenTree>) {
    let Piece {
        mut trees,
        is_value,
        has_label,
    } = piece;
    if !has_label {
        if let Ok(expr) = syn::parse2(trees.iter().cloned().collect()) {
            return (Some(expr), Vec::new());
        }
    }
    if !is_value {
        return (None, if has_label { Vec::new() } else { trees });
    }
    let first = trees.first().cloned().into_iter().collect();
    let expr = syn::parse2(first).ok();
    if expr.is_some() {
        trees.remove(0);
    }
    (expr, trees)
}

/// Cut a group at `,`, `;`, `=>` and at the `:` or `=` after a label.
/// Operation: one pass, separator kinds read off in a closure.
fn cut_at_separators(group: TokenStream) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut piece = Piece::default();
    let mut trees = group.into_iter().peekable();
    let mut glued = false;
    while let Some(tree) = trees.next() {
        let next = match trees.peek() {
            Some(TokenTree::Punct(p)) => Some(p.as_char()),
            _ => None,
        };
        let cut = match &tree {
            TokenTree::Punct(p) if !glued => separator(p, next),
            _ => Separator::None,
        };
        glued = matches!(&tree, TokenTree::Punct(p) if p.spacing() == Spacing::Joint);
        if matches!(cut, Separator::None) {
            piece.trees.push(tree);
            continue;
        }
        piece.has_label = matches!(cut, Separator::Colon | Separator::Equals);
        pieces.push(std::mem::take(&mut piece));
        piece.is_value = matches!(cut, Separator::Equals | Separator::Arrow);
        if matches!(cut, Separator::Arrow) {
            trees.next();
        }
    }
    pieces.push(piece);
    pieces
}

/// What a punctuation mark means between two pieces.
enum Separator {
    None,
    /// `:` after a key or a name.
    Colon,
    /// `=` after a name or a pattern.
    Equals,
    /// `=>`, two tokens.
    Arrow,
    End,
}

/// Classify a mark that is not the second half of an operator.
/// Operation: character dispatch, no own calls.
fn separator(mark: &Punct, next: Option<char>) -> Separator {
    let joined = (mark.spacing() == Spacing::Joint).then_some(next).flatten();
    match (mark.as_char(), joined) {
        (',' | ';', _) => Separator::End,
        ('=', Some('>')) => Separator::Arrow,
        (':', None) => Separator::Colon,
        ('=', None) => Separator::Equals,
        _ => Separator::None,
    }
}
