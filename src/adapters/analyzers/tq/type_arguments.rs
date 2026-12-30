//! Whether an argument of an `impl`'s type, as the source writes it, is the
//! one a coverage symbol records.

use crate::adapters::shared::path_segments;

/// Whether the argument `written` in the source is `recorded` in a symbol:
/// the same shape once paths are cut to their last name and lifetimes and
/// blanks left out (`Vec<u8>` is `alloc::vec::Vec<u8>`, `&'static u8` is
/// `&u8`), and each path the source writes the end of one the symbol has
/// (`m::C` and `crate::m::C` are `probe::m::C`, not `probe::n::C`).
/// Operation: token comparison, own calls in closures.
pub(crate) fn same_argument(written: &str, recorded: &str) -> bool {
    let (own, theirs) = (type_tokens(written), type_tokens(recorded));
    let shape = |tokens: &[Token]| -> Vec<String> {
        let last = |path: &Vec<String>| path.last().cloned().unwrap_or_default();
        tokens
            .iter()
            .map(|t| match t {
                Token::Path(path) => last(path),
                Token::Mark(mark) => mark.to_string(),
            })
            .collect()
    };
    let paths = |tokens: &[Token]| -> Vec<Vec<String>> {
        let path = |t: &Token| match t {
            Token::Path(path) => Some(path.clone()),
            Token::Mark(_) => None,
        };
        tokens.iter().filter_map(path).collect()
    };
    let (own_paths, their_paths) = (paths(&own), paths(&theirs));
    // `crate::`, `self::` and `super::` say where a path starts, which no
    // symbol writes.
    let rooted = |name: &String| matches!(name.as_str(), "crate" | "self" | "super");
    let ends = |(mine, other): (&Vec<String>, &Vec<String>)| {
        let from = mine.iter().take_while(|n| rooted(n)).count();
        other.ends_with(&mine[from..])
    };
    shape(&own) == shape(&theirs) && own_paths.iter().zip(&their_paths).all(ends)
}

/// A piece of a type as text: a path by its names, or any other character.
#[derive(Debug, PartialEq)]
enum Token {
    Path(Vec<String>),
    Mark(char),
}

/// The pieces of `ty`, blanks and lifetimes left out.
/// Operation: one pass over the characters.
fn type_tokens(ty: &str) -> Vec<Token> {
    let in_path = |c: char| c.is_alphanumeric() || c == '_' || c == ':';
    let compact: String = without_lifetimes(ty)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut out = Vec::new();
    let mut piece = String::new();
    let flush = |piece: &mut String, out: &mut Vec<Token>| {
        if !piece.is_empty() {
            out.push(Token::Path(piece.split("::").map(str::to_string).collect()));
            piece.clear();
        }
    };
    for c in compact.chars() {
        if in_path(c) {
            piece.push(c);
        } else {
            flush(&mut piece, &mut out);
            out.push(Token::Mark(c));
        }
    }
    flush(&mut piece, &mut out);
    out
}

/// `ty` without its lifetimes (`&'static u8` → `& u8`): a symbol has none.
/// A `char` literal (`'a'` of `B<'a'>`) is a value, and stays.
/// Operation: one pass over the characters, own call in a closure.
fn without_lifetimes(ty: &str) -> String {
    let literal_end = |at: usize| path_segments::char_literal_end(ty, at);
    let mut out = String::new();
    let mut lifetime = false;
    let mut literal_until = 0;
    for (at, c) in ty.char_indices() {
        if at < literal_until {
            out.push(c);
            continue;
        }
        if let Some(end) = literal_end(at) {
            literal_until = end;
            lifetime = false;
            out.push(c);
            continue;
        }
        let word = c.is_alphanumeric() || c == '_';
        lifetime = (lifetime && word) || c == '\'';
        if !lifetime {
            out.push(c);
        }
    }
    out
}
