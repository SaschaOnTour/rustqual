//! The segments of a path written as text, where type arguments may hold
//! paths of their own: a call path as the IOSP visitor records it
//! (`G<m::Two>::a`), a demangled symbol.

/// `path` cut at every `::` outside angle brackets: `G<m::Two>::a` gives
/// `G<m::Two>` and `a`. The `>` of an arrow (`fn(u8) -> u8`) closes nothing,
/// nor does one in a `char` literal (`G<'>'>`).
/// Operation: one scan over the bytes, own call in a closure.
pub(crate) fn segments(path: &str) -> Vec<&str> {
    let literal_end = |at: usize| char_literal_end(path, at);
    let bytes = path.as_bytes();
    let mut depth = 0usize;
    let mut start = 0;
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                if let Some(end) = literal_end(i) {
                    i = end;
                    continue;
                }
            }
            b'<' => depth += 1,
            b'>' if i == 0 || bytes[i - 1] != b'-' => depth = depth.saturating_sub(1),
            b':' if depth == 0 && bytes.get(i + 1) == Some(&b':') => {
                found.push(&path[start..i]);
                start = i + 2;
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    found.push(&path[start..]);
    found
}

/// Where the `char` literal that starts at byte `at` of `text` ends (the byte
/// after its closing quote): `'a'`, `'<'`, `'\''`, `'\u{3c}'`. `None` where
/// the quote starts a lifetime (`'a`, `'static`) or nothing.
/// Operation: a look at the characters behind the quote.
pub(crate) fn char_literal_end(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?.strip_prefix('\'')?;
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    let close = match first {
        // An escape: the character behind the backslash, then up to the
        // closing quote (`\u{3c}` has more).
        '\\' => {
            chars.next()?;
            chars.find(|(_, c)| *c == '\'')?.0
        }
        _ => chars.next().filter(|(_, c)| *c == '\'')?.0,
    };
    Some(at + 1 + close + 1)
}
