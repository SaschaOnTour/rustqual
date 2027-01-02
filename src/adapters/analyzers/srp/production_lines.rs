//! Counting a file's production lines for the `file_length` check.
//!
//! Two passes over the source text. The first blanks out every item marked
//! `#[cfg(test)]` and what no build has, located in the AST because where an
//! item ends is not a question a line scan can answer. The second counts the lines that still hold
//! code, telling comments apart from comment marks inside literals.

use syn::spanned::Spanned;
use syn::visit::Visit;

use crate::adapters::shared::cfg_prune::Extent;
use crate::adapters::shared::cfg_test::has_cfg_test;
use crate::adapters::shared::item_shape::{
    foreign_item_attrs, impl_item_attrs, item_attrs, trait_item_attrs,
};

/// Count the lines that hold production code: not blank, not only comment,
/// not part of an item marked `#[cfg(test)]`, and not in `absent`, where the
/// code no build has stood.
/// Integration: blank the test items and the absent code, count what is left.
pub(crate) fn count_production_lines(source: &str, absent: &[Extent]) -> usize {
    let source = source.trim_start_matches('\u{feff}');
    count_code_lines(&without_cfg_test_items(source, absent))
}

/// A region of source text, as the parser reports it.
type Region = (proc_macro2::LineColumn, proc_macro2::LineColumn);

/// Collects the regions of the outermost `#[cfg(test)]` items.
#[derive(Default)]
struct CfgTestItems {
    regions: Vec<Region>,
}

impl CfgTestItems {
    /// Record `node` if it is test-only. Returns whether it was.
    /// Operation: attribute check hidden in a closure, span read.
    fn take(&mut self, attrs: &[syn::Attribute], node: &impl Spanned) -> bool {
        let is_test = |a: &[syn::Attribute]| has_cfg_test(a);
        let marked = is_test(attrs);
        if marked {
            let span = node.span();
            self.regions.push((span.start(), span.end()));
        }
        marked
    }
}

impl<'ast> Visit<'ast> for CfgTestItems {
    fn visit_item(&mut self, node: &'ast syn::Item) {
        if !self.take(item_attrs(node), node) {
            syn::visit::visit_item(self, node);
        }
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        if !self.take(impl_item_attrs(node), node) {
            syn::visit::visit_impl_item(self, node);
        }
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        if !self.take(trait_item_attrs(node), node) {
            syn::visit::visit_trait_item(self, node);
        }
    }

    fn visit_foreign_item(&mut self, node: &'ast syn::ForeignItem) {
        let unparsed = |tokens: &proc_macro2::TokenStream| leading_attrs(tokens);
        let taken = match node {
            syn::ForeignItem::Verbatim(tokens) => self.take(&unparsed(tokens), node),
            _ => self.take(foreign_item_attrs(node), node),
        };
        if !taken {
            syn::visit::visit_foreign_item(self, node);
        }
    }
}

/// The outer attributes of an item `syn` hands over as raw tokens, as it does
/// for `safe fn` and `safe static` in an `unsafe extern` block.
/// Operation: a parser over the token stream, no own calls.
fn leading_attrs(tokens: &proc_macro2::TokenStream) -> Vec<syn::Attribute> {
    use syn::parse::Parser;
    let parser = |input: syn::parse::ParseStream<'_>| {
        let attrs = syn::Attribute::parse_outer(input)?;
        input.parse::<proc_macro2::TokenStream>()?;
        Ok(attrs)
    };
    parser.parse2(tokens.clone()).unwrap_or_default()
}

/// The regions of `source` covered by `#[cfg(test)]` items. The text is parsed
/// here rather than taken from the pipeline, whose AST has been through macro
/// expansion. A file without the words, or one that does not parse, has none.
/// Operation: guard + parse, visitor driven through the trait.
fn cfg_test_regions(source: &str) -> Vec<Region> {
    if !source.contains("cfg") || !source.contains("test") {
        return Vec::new();
    }
    let Ok(file) = syn::parse_file(source) else {
        return Vec::new();
    };
    let mut items = CfgTestItems::default();
    items.visit_file(&file);
    items.regions
}

/// `source` with every `#[cfg(test)]` item and every extent of `absent`
/// overwritten by spaces. Line breaks stay, and so does anything sharing a
/// line with such an item.
/// Operation: position tracking over the characters, own call in a closure.
fn without_cfg_test_items(source: &str, absent: &[Extent]) -> String {
    let find = |s: &str| cfg_test_regions(s);
    let place = |at: proc_macro2::LineColumn| (at.line, at.column);
    let mut regions: Vec<Extent> = find(source)
        .into_iter()
        .map(|(start, end)| (place(start), place(end)))
        .chain(absent.iter().copied())
        .collect();
    // By where they start, so one cursor is enough: a region that ended
    // stays behind one that did not, and is dropped with it.
    regions.sort_unstable();
    let mut pending = regions.iter().peekable();
    let (mut line, mut column) = (1, 0);
    source
        .chars()
        .map(|c| {
            let here = (line, column);
            if c == '\n' {
                (line, column) = (line + 1, 0);
                return c;
            }
            column += 1;
            while pending.next_if(|(_, end)| *end <= here).is_some() {}
            let inside = pending.peek().is_some_and(|(start, _)| *start <= here);
            if inside {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// What the scanner is in the middle of.
#[derive(Clone, Copy)]
enum State {
    Code,
    /// A block comment, `depth` levels deep: Rust's block comments nest.
    BlockComment(usize),
    Str,
    /// A raw string closed by a quote and this many `#`.
    RawStr(usize),
}

/// One scanning step: how far it went, what follows, whether it saw code.
struct Step {
    len: usize,
    next: State,
    is_code: bool,
}

impl Step {
    fn code(len: usize, next: State) -> Self {
        Self {
            len,
            next,
            is_code: true,
        }
    }

    fn silent(len: usize, next: State) -> Self {
        Self {
            len,
            next,
            is_code: false,
        }
    }
}

/// Number of lines in `source` with anything on them besides whitespace and
/// comments.
/// Operation: drives the scanner and counts, step function in a closure.
fn count_code_lines(source: &str) -> usize {
    let chars: Vec<char> = source.chars().collect();
    let advance = |state: State, rest: &[char]| step(state, rest);
    let (mut at, mut state, mut count, mut line_has_code) = (0, State::Code, 0, false);
    while at < chars.len() {
        let taken = advance(state, &chars[at..]);
        line_has_code |= taken.is_code;
        let end = (at + taken.len).min(chars.len());
        for _ in chars[at..end].iter().filter(|c| **c == '\n') {
            count += usize::from(line_has_code);
            line_has_code = false;
        }
        (at, state) = (end, taken.next);
    }
    count + usize::from(line_has_code)
}

/// Integration: dispatch on the scanner state.
fn step(state: State, rest: &[char]) -> Step {
    match state {
        State::Code => in_code(rest),
        State::BlockComment(depth) => in_block_comment(depth, rest),
        State::Str => in_string(rest),
        State::RawStr(hashes) => in_raw_string(hashes, rest),
    }
}

/// Operation: classifies what starts here; lookaheads in closures.
fn in_code(rest: &[char]) -> Step {
    let quote_len = |r: &[char]| char_literal_len(r);
    let word = |r: &[char]| word_step(r);
    match (rest[0], rest.get(1)) {
        ('/', Some('/')) => {
            let len = rest.iter().position(|c| *c == '\n').unwrap_or(rest.len());
            Step::silent(len, State::Code)
        }
        ('/', Some('*')) => Step::silent(2, State::BlockComment(1)),
        ('"', _) => Step::code(1, State::Str),
        ('\'', _) => Step::code(quote_len(rest), State::Code),
        (c, _) if c.is_alphanumeric() || c == '_' => word(rest),
        (c, _) if c.is_whitespace() => Step::silent(1, State::Code),
        _ => Step::code(1, State::Code),
    }
}

/// A whole identifier or keyword, or the opening of a raw string: only the
/// words `r`, `br` and `cr` open one, so `bar"…"` and `r#type` do not.
/// Operation: word scan + prefix check, no own calls.
fn word_step(rest: &[char]) -> Step {
    let len = rest
        .iter()
        .position(|c| !c.is_alphanumeric() && *c != '_')
        .unwrap_or(rest.len());
    let hashes = rest[len..].iter().take_while(|c| **c == '#').count();
    let raw_prefix = matches!(rest[..len], ['r'] | ['b', 'r'] | ['c', 'r']);
    if raw_prefix && rest.get(len + hashes) == Some(&'"') {
        Step::code(len + hashes + 1, State::RawStr(hashes))
    } else {
        Step::code(len, State::Code)
    }
}

/// Characters in an unescaped literal such as `'x'`.
const PLAIN_CHAR_LITERAL: usize = 3;
/// Characters before the closing quote can appear in an escaped literal: the
/// opening quote, the backslash and the escaped character.
const ESCAPE_HEAD: usize = 3;

/// Length of the character literal starting at the `'` in `rest`, or 1 when it
/// is a lifetime or label.
/// Operation: lookahead, no own calls.
fn char_literal_len(rest: &[char]) -> usize {
    match (rest.get(1), rest.get(2)) {
        (Some('\\'), _) => rest
            .iter()
            .skip(ESCAPE_HEAD)
            .position(|c| *c == '\'')
            .map_or(1, |i| ESCAPE_HEAD + i + 1),
        (Some(_), Some('\'')) => PLAIN_CHAR_LITERAL,
        _ => 1,
    }
}

/// Operation: looks for a nested opener or a closer, no own calls.
fn in_block_comment(depth: usize, rest: &[char]) -> Step {
    match (rest[0], rest.get(1)) {
        ('/', Some('*')) => Step::silent(2, State::BlockComment(depth + 1)),
        ('*', Some('/')) if depth == 1 => Step::silent(2, State::Code),
        ('*', Some('/')) => Step::silent(2, State::BlockComment(depth - 1)),
        _ => Step::silent(1, State::BlockComment(depth)),
    }
}

/// Operation: escape and closing-quote handling, no own calls.
fn in_string(rest: &[char]) -> Step {
    let (len, next) = match (rest[0], rest.get(1)) {
        // An escaped line break is left for the line counter to see.
        ('\\', Some('\n')) => (1, State::Str),
        ('\\', Some(_)) => (2, State::Str),
        ('"', _) => (1, State::Code),
        _ => (1, State::Str),
    };
    Step {
        len,
        next,
        is_code: !rest[0].is_whitespace(),
    }
}

/// Operation: closing-delimiter check, no own calls.
fn in_raw_string(hashes: usize, rest: &[char]) -> Step {
    let closes =
        rest[0] == '"' && rest.len() > hashes && rest[1..=hashes].iter().all(|c| *c == '#');
    if closes {
        Step::code(hashes + 1, State::Code)
    } else {
        Step {
            len: 1,
            next: State::RawStr(hashes),
            is_code: !rest[0].is_whitespace(),
        }
    }
}
