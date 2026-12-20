//! Where in a file certain names stand, as the text has it: also where the index
//! has nothing to say, in a macro body or in a string.

use std::collections::HashSet;

use proc_macro2::{Delimiter, Group, Ident, TokenStream, TokenTree};

use super::contexts::{place_of, Place};
use super::forms::{form_at, forms_in, is_own_field, Form};
use super::macro_names::{is_declaring_block, is_signature, macro_before, Reader as ReadBy};
use crate::adapters::analyzers::dry::attribute_refs::BUILT_IN;
use crate::adapters::analyzers::dry::doc_scan::{DocLine, DocScanner};
use crate::adapters::shared::text_names::{members_in, placeholder_names};

/// How a name stands in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// As a name, at this place.
    At(Place),
    /// As part of the text at this place: a placeholder, an expression in an
    /// attribute.
    InText(Place),
    /// In the example of a doc comment, which is a test.
    InExample,
}

/// A name, how it stands in the file, and how it is written.
type Found = (String, Standing, Form);

/// The wanted names in `source` and how they stand there. A comment names
/// nothing, except a doc comment's examples.
/// Integration: look, then read the tokens.
pub(super) fn standing_names(
    source: &str,
    wanted: &HashSet<&str>,
    own_macros: &HashSet<String>,
) -> Vec<Found> {
    let mentioned: Vec<&str> = words(source).filter(|word| wanted.contains(word)).collect();
    if mentioned.is_empty() {
        return Vec::new();
    }
    let unread = || {
        mentioned
            .iter()
            .map(|word| (word.to_string(), Standing::InText((1, 0)), Form::Any))
    };
    let tokens = without_shebang(source).parse::<TokenStream>();
    tokens.map_or_else(
        |_| unread().collect(),
        |tokens| {
            let mut reader = Reader::with(own_macros);
            reader.read(tokens, &Form::Free, false);
            let found = reader.found.into_iter();
            found
                .filter(|(name, ..)| wanted.contains(name.as_str()))
                .collect()
        },
    )
}

/// Trivial: split.
fn words(source: &str) -> impl Iterator<Item = &str> {
    source.split(|c: char| !(c.is_alphanumeric() || c == '_'))
}

/// A first line `#!/usr/bin/env …` is no token. The lines keep their numbers.
/// Operation: prefix test, no own calls.
pub(super) fn without_shebang(source: &str) -> &str {
    let is_shebang = source.starts_with("#!") && !source.starts_with("#![");
    match source.find('\n') {
        Some(end) if is_shebang => &source[end..],
        _ => source,
    }
}

struct Reader<'a> {
    own_macros: &'a HashSet<String>,
    /// Whether a macro gets what is being read.
    in_macro: bool,
    found: Vec<Found>,
    docs: DocScanner,
}

impl<'a> Reader<'a> {
    /// Trivial: constructor.
    fn with(own_macros: &'a HashSet<String>) -> Self {
        Self {
            own_macros,
            in_macro: false,
            found: Vec::new(),
            docs: DocScanner::default(),
        }
    }

    /// `alone` is how a name with nothing in front of it is written here.
    /// Operation: recursion over the groups, own calls in closures.
    fn read(&mut self, tokens: TokenStream, alone: &Form, in_attribute: bool) {
        let in_macro = self.in_macro;
        let form = |tokens: &[TokenTree], at| match form_at(tokens, at, alone.clone()) {
            Form::Declared if in_macro && is_signature(tokens, at) => Form::Any,
            _ if in_attribute && is_own_field(tokens, at) => Form::Declared,
            form => form,
        };
        let is_handed = |tokens: &[TokenTree], at| {
            macro_before(tokens, at).is_some() || (in_macro && !is_declaring_block(tokens, at))
        };
        let place = |ident: &Ident| place_of(ident);
        let own_macros = self.own_macros;
        let inside = |tokens: &[TokenTree], at| form_inside(tokens, at, own_macros);
        let starts_attribute = |tokens: &[TokenTree], at| is_attribute(tokens, at);
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Ident(ident) => {
                    // The comment before is over, whether its example was or not.
                    self.docs = DocScanner::default();
                    let name = ident.to_string();
                    let name = name.trim_start_matches("r#").to_string();
                    let stands = Standing::At(place(ident));
                    self.found.push((name, stands, form(&tokens, at)));
                }
                TokenTree::Literal(literal) => {
                    let start = literal.span().start();
                    let text = (literal.to_string(), (start.line, start.column));
                    self.read_text(text, in_attribute);
                }
                TokenTree::Group(group) => {
                    let is_attribute = starts_attribute(&tokens, at);
                    let form = inside(&tokens, at).unwrap_or_else(|| alone.clone());
                    self.in_macro = is_handed(&tokens, at);
                    self.read_group(group, &form, in_attribute || is_attribute);
                    self.in_macro = in_macro;
                }
                TokenTree::Punct(_) => {}
            }
        }
    }

    /// A placeholder, and in an attribute what reads as Rust.
    /// Operation: two lists, own calls in closures.
    fn read_text(&mut self, (text, place): (String, Place), in_attribute: bool) {
        let text = text.as_str();
        let placeholders = placeholder_names(text).into_iter();
        let mut names: Vec<_> = placeholders.map(|n| (n, Form::Placeholder)).collect();
        let members = members_in(text).into_iter();
        names.extend(members.map(|(name, is_called)| match is_called {
            true => (name, Form::Called),
            false => (name, Form::Member),
        }));
        let read = || names_of_expression(text);
        if in_attribute {
            names.extend(read());
        }
        let found = names.into_iter();
        self.found
            .extend(found.map(|(name, form)| (name, Standing::InText(place), form)));
    }

    /// A doc comment, whose lines follow each other, or tokens like any other.
    /// Operation: dispatch, own calls in closures.
    fn read_group(&mut self, group: &Group, alone: &Form, in_attribute: bool) {
        let doc = |tokens| doc_text(tokens).filter(|_| in_attribute);
        let mut read_doc = |line: &str| self.read_doc(line);
        match doc(&group.stream()) {
            Some(text) => text.lines().for_each(&mut read_doc),
            None => self.read(group.stream(), alone, in_attribute),
        }
    }

    /// Operation: one match, own calls in closures.
    fn read_doc(&mut self, line: &str) {
        let code = || {
            // `# ` hides a line of the example, and a bracket may be closed in
            // another line.
            let code = line.trim_start().trim_start_matches("# ");
            let read = |keeps_text: bool| {
                let mut in_text = false;
                let without_bracket = |c: char| {
                    in_text ^= c == '"';
                    match c {
                        '(' | ')' | '[' | ']' | '{' | '}' if !(keeps_text && in_text) => ' ',
                        _ => c,
                    }
                };
                let code: String = code.chars().map(without_bracket).collect();
                code.parse::<TokenStream>()
            };
            // Where `\"` or `'"'` mislead, a text goes without its brackets.
            read(true).or_else(|_| read(false)).map(forms_in).ok()
        };
        let mut add = |names: Vec<(String, Form)>| {
            let names = names.into_iter();
            let names = names.map(|(name, form)| (name, Standing::InExample, form));
            self.found.extend(names);
        };
        match self.docs.line(line) {
            // What cannot be read is no Rust.
            DocLine::Example(_) => add(code().unwrap_or_default()),
            DocLine::Fence | DocLine::Prose(_) => {}
        }
    }
}

/// How a lone name is written in the group at `at`, if a macro or an attribute
/// gets it. The words of `serde` and of the compiler are their own.
/// Operation: one match, own calls in closures.
fn form_inside(tokens: &[TokenTree], at: usize, own: &HashSet<String>) -> Option<Form> {
    let is_own = |name: &String| ReadBy::of_macro(name, own) == ReadBy::OwnMacro;
    let macro_name = || macro_before(tokens, at);
    let of_attribute = |group: &Group| {
        let name = group.stream().into_iter().next()?.to_string();
        let is_own_word = name == "serde" || BUILT_IN.contains(&name.as_str());
        Some(if is_own_word {
            Form::Declared
        } else {
            Form::Free
        })
    };
    let is_attribute = || is_attribute(tokens, at);
    match &tokens[at] {
        TokenTree::Group(group) if is_attribute() => of_attribute(group),
        _ => macro_name().filter(is_own).map(|_| Form::Any),
    }
}

/// Whether `#[…]` or `#![…]` is at `at`.
/// Operation: two tokens back, no own calls.
fn is_attribute(tokens: &[TokenTree], at: usize) -> bool {
    let is = |n: usize, c| {
        let before = at.checked_sub(n).and_then(|at| tokens.get(at));
        matches!(before, Some(TokenTree::Punct(p)) if p.as_char() == c)
    };
    let is_bracket =
        matches!(&tokens[at], TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket);
    is_bracket && (is(1, '#') || (is(1, '!') && is(2, '#')))
}

/// The text of `doc = "…"`, as a doc comment arrives: one for each `///`, one
/// for all of `/** … */`.
/// Operation: token match, no own calls.
fn doc_text(tokens: &TokenStream) -> Option<String> {
    let mut tokens = tokens.clone().into_iter();
    match (tokens.next()?, tokens.next()?, tokens.next()?) {
        (TokenTree::Ident(doc), TokenTree::Punct(_), TokenTree::Literal(text)) if doc == "doc" => {
            let text = syn::parse_str::<syn::LitStr>(&text.to_string());
            text.ok().map(|text| text.value())
        }
        _ => None,
    }
}

/// The names in a text that reads as an expression or a type, as
/// `"b::len() + 1"` and `"Option<Hex>"` do.
/// Operation: parse, own call in the closure.
fn names_of_expression(literal: &str) -> Vec<(String, Form)> {
    let names = |text: syn::LitStr| {
        let is_type = || text.parse::<syn::Type>().is_ok();
        let is_rust = text.parse::<syn::Expr>().is_ok() || is_type();
        let tokens = is_rust.then(|| text.parse::<TokenStream>());
        tokens.map(|tokens| forms_in(tokens.unwrap_or_default()))
    };
    let text = syn::parse_str::<syn::LitStr>(literal).ok();
    text.and_then(names).unwrap_or_default()
}
