//! What a coverage report's symbol names: the function and what owns it.
//!
//! `llvm-cov` writes Rust's v0 mangling (`_RNvMCs…NtB2_1B1q`) or the legacy
//! form (`_ZN…17h<hash>E`). Both are read by `rustc-demangle`, the
//! compiler's own demangler: a scanner of `<len><name>` segments took
//! back-references (`B2_`) and type arguments for names.

use crate::adapters::shared::path_segments;

/// The function a symbol names and the names in front of it: modules, outer
/// functions, the type and trait of an `impl` with their arguments
/// (`<crate::B<u8> as crate::T>::q` → `q`, `[crate, B, u8, as, crate, T]`).
/// A closure or shim counts as its function. A plain name, as a
/// hand-written report has it, has nothing in front. `None` where the symbol
/// names no function.
/// Operation: path splitting, own calls in closures.
pub(crate) fn function_of(symbol: &str) -> Option<(String, Vec<String>)> {
    let path = format!("{:#}", rustc_demangle::demangle(symbol));
    let segments = path_segments::segments(&path);
    // A `<…>` after a name holds its type arguments; one in front is the
    // type of an `impl`. `{closure#0}`, `{shim:…}` are no names.
    let mut named: Vec<&str> = segments
        .iter()
        .enumerate()
        .filter(|(i, s)| !s.starts_with('{') && !(*i > 0 && s.starts_with('<')))
        .map(|(_, s)| *s)
        .collect();
    // The name alone: `<…>` segments are left out above.
    let bare = |s: &str| s.split('<').next().unwrap_or(s).trim().to_string();
    let name = named.pop().map(bare).filter(|n| !n.is_empty())?;
    let words = named.iter().flat_map(|segment| {
        let parts = segment.split(|c: char| !(c.is_alphanumeric() || c == '_'));
        parts.filter(|w| !w.is_empty()).map(str::to_string)
    });
    Some((name, words.collect()))
}

/// The arguments of the type an `impl` symbol names, in order, as written
/// (`<crate::B<u8, a::C> as crate::T>::q` → `u8`, `a::C`). Empty for a
/// symbol of no `impl` or of a type without arguments.
/// Operation: path splitting, own calls in closures.
pub(crate) fn impl_arguments(symbol: &str) -> Vec<String> {
    let path = format!("{:#}", rustc_demangle::demangle(symbol));
    let segments = path_segments::segments(&path);
    let Some(own) = segments.first().filter(|s| s.starts_with('<')) else {
        return Vec::new();
    };
    let inner = own.strip_prefix('<').and_then(|s| s.strip_suffix('>'));
    let ty = inner
        .map(|inner| split_top(inner, " as ")[0])
        .unwrap_or_default();
    type_arguments(ty)
}

/// The arguments of a type as written (`B<u8, a::C<T>>` → `u8`, `a::C<T>`),
/// in order.
/// Operation: bracket slicing, own calls in closures.
pub(crate) fn type_arguments(ty: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (ty.find('<'), ty.rfind('>')) else {
        return Vec::new();
    };
    let Some(inner) = ty.get(open + 1..close) else {
        return Vec::new();
    };
    let trimmed = |arg: &str| arg.trim().to_string();
    split_top(inner, ",").into_iter().map(trimmed).collect()
}

/// `text` split at `separator` outside angle brackets.
/// Operation: depth-tracking scan.
fn split_top<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let bytes = text.as_bytes();
    let (mut depth, mut start, mut out) = (0usize, 0usize, Vec::new());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => depth += 1,
            b'>' if i == 0 || bytes[i - 1] != b'-' => depth = depth.saturating_sub(1),
            _ if depth == 0 && bytes[i..].starts_with(separator.as_bytes()) => {
                out.push(&text[start..i]);
                start = i + separator.len();
                i = start;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(&text[start..]);
    out
}
