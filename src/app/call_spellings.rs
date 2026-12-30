//! How an own call is written, as the resolver reads it: the names a
//! function answers to, a call's paths as its imports write them, without
//! type arguments or roots.

use crate::adapters::analyzers::iosp::{FunctionAnalysis, WrittenCall};
use crate::adapters::shared::path_segments;

/// The names a call can end in for `f`: a free function's name, a method's
/// type and name and `.name()` if it takes `self`; raw names without `r#`.
/// Operation: string building.
pub(crate) fn item_spellings(f: &FunctionAnalysis) -> Vec<String> {
    let name = f.name.trim_start_matches("r#");
    match f.parent_type.as_deref() {
        None => vec![name.to_string()],
        Some(parent) => {
            let bare = parent.split('<').next().unwrap_or(parent).trim();
            let bare = bare.trim_start_matches("r#");
            let method = f.has_receiver.then(|| format!(".{name}()"));
            std::iter::once(format!("{bare}::{name}"))
                .chain(method)
                .collect()
        }
    }
}

/// A call's path with `Self::` written as the caller's type (`S::b`).
/// Operation: prefix replacement.
pub(crate) fn with_own_type(path: &str, caller: &FunctionAnalysis) -> String {
    let own = caller.parent_type.as_deref();
    match (path.strip_prefix("Self::"), own) {
        (Some(rest), Some(own)) => {
            let bare = own.split('<').next().unwrap_or(own).trim();
            format!("{}::{rest}", bare.trim_start_matches("r#"))
        }
        _ => path.to_string(),
    }
}

/// A path without the arguments of its segments, and the segment in front of
/// the name with them, if it has any: `G<u8>::mk` → (`G::mk`, `G<u8>`),
/// `G<m::Two>::a` → (`G::a`, `G<m::Two>`).
/// Operation: segment scan.
pub(crate) fn without_type_arguments(path: &str) -> (String, Option<String>) {
    let segments = path_segments::segments(path);
    let plain = |s: &&str| s.split('<').next().unwrap_or(s).to_string();
    let typed = segments
        .len()
        .checked_sub(2)
        .map(|at| segments[at])
        .filter(|s| s.contains('<'));
    (
        segments.iter().map(plain).collect::<Vec<_>>().join("::"),
        typed.map(str::to_string),
    )
}

/// The paths `call` of `f` is written as, as its imports write them; the
/// call itself where none is recorded (a method call).
/// Operation: lookup with a default.
pub(crate) fn written_as(f: &FunctionAnalysis, call: &str) -> Vec<WrittenCall> {
    match f.call_paths.get(call) {
        Some(paths) if !paths.is_empty() => paths.clone(),
        _ => vec![WrittenCall::plain(call)],
    }
}

/// A path without the roots it starts from (`crate::m::g` → `m::g`).
/// Operation: prefix stripping.
pub(crate) fn without_roots(path: &str) -> &str {
    let mut rest = path;
    while let Some(next) = ["crate::", "self::", "super::"]
        .iter()
        .find_map(|root| rest.strip_prefix(root))
    {
        rest = next;
    }
    rest
}

/// A type or a trait as written, as two spellings of one compare: blanks and
/// raw markers left out (`impl r#S` is `S`, `G<r#u8>` is `G<u8>`). A root
/// (`crate::C`) stays: whether it names the `C` another module writes
/// depends on where each stands.
/// Operation: filter and replace.
pub(crate) fn canonical(written: &str) -> String {
    let compact: String = written.chars().filter(|c| !c.is_whitespace()).collect();
    compact.replace("r#", "")
}
