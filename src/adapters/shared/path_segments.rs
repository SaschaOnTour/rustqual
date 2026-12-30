//! The segments of a path written as text, where type arguments may hold
//! paths of their own: a call path as the IOSP visitor records it
//! (`G<m::Two>::a`), a demangled symbol.

/// `path` cut at every `::` outside angle brackets: `G<m::Two>::a` gives
/// `G<m::Two>` and `a`. The `>` of an arrow (`fn(u8) -> u8`) closes nothing.
/// Operation: one scan over the bytes.
pub(crate) fn segments(path: &str) -> Vec<&str> {
    let bytes = path.as_bytes();
    let mut depth = 0usize;
    let mut start = 0;
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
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
