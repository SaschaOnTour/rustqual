//! Rust expressions inside a macro's own syntax: the `work` of
//! `phf_map! { "a" => work }`.

use proc_macro2::{Delimiter, Group, Punct, Spacing, TokenStream, TokenTree};

/// A run of tokens between two separators.
#[derive(Default)]
struct Piece {
    trees: Vec<TokenTree>,
    /// It follows `=` or `=>`, so it starts with a value.
    is_value: bool,
    /// It precedes `:` or `=`, so it is a label — a key, a type or what is
    /// bound — or at least ends with one.
    has_label: bool,
}

/// Cut unfamiliar syntax at its separators and keep every piece that reads as
/// an expression; look inside the groups of those that do not. Second, the
/// tokens no expression covers, piece by piece: a group looked into is left
/// there empty, so `GET "/x" work(id)` still shows the call.
/// Operation: worklist over the groups, own calls hidden in closures.
pub(super) fn readable_pieces(tokens: &TokenStream) -> (Vec<syn::Expr>, TokenStream) {
    let cut = |group| cut_at_separators(group);
    let read = |piece| read_piece(piece);
    let is_code = |group: &Group| group.delimiter() == Delimiter::Brace;
    let mut groups = vec![tokens.clone()];
    let mut exprs = Vec::new();
    let mut rest = TokenStream::new();
    while let Some(group) = groups.pop() {
        for piece in cut(group) {
            let is_label = piece.has_label && !piece.is_value;
            let (expr, unread) = read(piece);
            exprs.extend(expr);
            rest.extend(unread.into_iter().map(|tree| match tree {
                // Of a label only the braces are code, in front of it.
                TokenTree::Group(inner) if !is_label || is_code(&inner) => {
                    groups.push(inner.stream());
                    Group::new(inner.delimiter(), TokenStream::new()).into()
                }
                other => other,
            }));
            rest.extend([TokenTree::from(Punct::new(';', Spacing::Alone))]);
        }
    }
    (exprs, rest)
}

/// The expressions an attribute's arguments give as values. Its own words are
/// left out — a flag, a key, the name in front of a nested list — unless
/// `lone_names` says that a name standing alone is a value as well. So it is in
/// the nested list of an option `taking_names`.
/// Operation: worklist over the groups, own calls hidden in closures.
pub(super) fn attribute_values(
    tokens: &TokenStream,
    lone_names: bool,
    taking_names: &[&str],
) -> Vec<syn::Expr> {
    let cut = |group| cut_at_separators(group);
    let read = |piece| read_piece(piece).0;
    let mut groups = vec![(tokens.clone(), lone_names)];
    let mut exprs = Vec::new();
    while let Some((group, lone_names)) = groups.pop() {
        for piece in cut(group) {
            match piece.trees.as_slice() {
                [TokenTree::Ident(_)] if !piece.is_value && !lone_names => {}
                [TokenTree::Ident(option), TokenTree::Group(nested)] if !piece.is_value => {
                    let takes_names = taking_names.iter().any(|name| option == name);
                    groups.push((nested.stream(), takes_names));
                }
                _ => exprs.extend(read(piece)),
            }
        }
    }
    exprs
}

/// The expression a piece holds, and the tokens that are not part of it. Not
/// everyone separates a value from the next label — `select!` arms with a
/// block, markup attributes — so a value is then read as the path, the call or
/// the one token it starts with.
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
        return (None, trees);
    }
    let in_path = |pair: &&[TokenTree]| pair.iter().any(is_colon);
    let path = 1 + trees.windows(2).take_while(in_path).count();
    let path = path + usize::from(trees.get(path).is_some_and(is_arguments));
    let rest = trees.split_off(path.min(trees.len()));
    // Cut inside a turbofish: `work::<String, i32>`. What starts with the `<`
    // is a tag, and keeps it.
    let is_open = |tree: &TokenTree| is_colon(tree) || is_mark(tree, '<');
    if let Some(end) = trees.iter().rposition(|tree| !is_open(tree)) {
        trees.truncate(end + 1);
    }
    match syn::parse2(trees.iter().cloned().collect()) {
        Ok(expr) => (Some(expr), rest),
        Err(_) => (None, trees.into_iter().chain(rest).collect()),
    }
}

/// The `(…)` of a call.
/// Operation: shape check, no own calls.
fn is_arguments(tree: &TokenTree) -> bool {
    matches!(tree, TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis)
}

/// Operation: shape check, no own calls.
fn is_mark(tree: &TokenTree, mark: char) -> bool {
    matches!(tree, TokenTree::Punct(p) if p.as_char() == mark)
}

/// Half of the `::` in `handlers::work`.
/// Integration: one shape asked for.
fn is_colon(tree: &TokenTree) -> bool {
    is_mark(tree, ':')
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
