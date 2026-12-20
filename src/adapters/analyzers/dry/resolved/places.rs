//! The places of an index, read against the text of their file.

use super::contexts::Place;
use crate::adapters::source::scip::{Occurrence, ScipIndex, SymbolId};

/// A name the index knows, as the file has it.
pub(super) struct Named<'a> {
    pub(super) place: Place,
    /// Without the `r#` of a raw identifier.
    pub(super) text: &'a str,
    /// What it means, `None` for something local.
    pub(super) symbol: Option<SymbolId>,
    /// What the indexes print about it: `let key: ClaimKey`.
    pub(super) printed: Vec<&'a str>,
    pub(super) defines: bool,
}

/// The names of a file, or `None` if the index was made from it in another
/// state: if a place cuts through a word, or lies behind the end of its line.
/// Operation: one pass over the places, own call in the closure.
pub(super) fn named_places<'a>(
    source: &'a str,
    (index, occurrences): (&'a ScipIndex, &[Occurrence]),
) -> Option<Vec<Named<'a>>> {
    let lines: Vec<&str> = source.lines().collect();
    let named = |occurrence: &Occurrence| {
        let line = lines.get(occurrence.line.checked_sub(1)?)?;
        let text = whole_word(line, occurrence.start, occurrence.end)?;
        let column = line[..occurrence.start].chars().count();
        Some(Named {
            place: (occurrence.line, column),
            text: plain(text),
            symbol: occurrence.symbol,
            printed: index.signatures(occurrence).collect(),
            defines: occurrence.defines,
        })
    };
    occurrences.iter().map(named).collect()
}

/// The bytes from `start` to `end`, unless a word goes on at either end or ends
/// in between. What an operator calls has a place too, also a blank or a comment
/// beside it.
/// Operation: boundary test, no own calls.
fn whole_word(line: &str, start: usize, end: usize) -> Option<&str> {
    let text = line.get(start..end)?;
    let of_word = |c: char| c.is_alphanumeric() || c == '_';
    let at_word = |c: Option<char>| c.is_some_and(of_word);
    let cut_before = at_word(line[..start].chars().next_back()) && text.starts_with(of_word);
    let cut_after = text.ends_with(of_word) && at_word(line[end..].chars().next());
    let is_torn = text.contains(of_word) && text.contains(char::is_whitespace);
    let is_comment = text.starts_with("//") || text.starts_with("/*");
    (is_comment || !(cut_before || cut_after || is_torn)).then_some(text)
}

/// Trivial: prefix.
pub(super) fn plain(name: &str) -> &str {
    name.strip_prefix("r#").unwrap_or(name)
}
