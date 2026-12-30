//! What a coverage report's symbol names: the function.
//!
//! `llvm-cov` writes Rust's v0 mangling (`_RNvMCs…NtB2_1B1q`) or the legacy
//! form (`_ZN…17h<hash>E`). Both are read by `rustc-demangle`, the
//! compiler's own demangler: a scanner of `<len><name>` segments took
//! back-references (`B2_`) and type arguments for names.

use crate::adapters::shared::path_segments;

/// The function a symbol names (`<crate::B<u8> as crate::T>::q` → `q`). A
/// closure or shim counts as its function. A plain name, as a hand-written
/// report has it, is that name. `None` where the symbol names no function.
/// Operation: path splitting, no own calls.
pub(crate) fn function_name(symbol: &str) -> Option<String> {
    let path = format!("{:#}", rustc_demangle::demangle(symbol));
    let segments = path_segments::segments(&path);
    // A `<…>` after a name holds its type arguments; one in front is the
    // type of an `impl`. `{closure#0}`, `{shim:…}` are no names.
    let last = segments
        .iter()
        .enumerate()
        .filter(|(i, s)| !s.starts_with('{') && !(*i > 0 && s.starts_with('<')))
        .map(|(_, s)| *s)
        .next_back()?;
    let name = last.split('<').next().unwrap_or(last).trim();
    (!name.is_empty()).then(|| name.to_string())
}
