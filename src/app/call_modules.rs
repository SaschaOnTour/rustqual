//! Which modules a function stands in and which module a call's path names,
//! for leaf reclassification: the module tree (`ModulePlaces`) says what a
//! file is, the qualified name adds the inline modules.

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::path_segments;
use crate::adapters::shared::reachability::{Module, ModulePlaces};

/// The words a path starts from rather than modules it goes through.
const PATH_ROOTS: [&str; 3] = ["crate", "self", "super"];

/// Whether `segment` is a module a path goes through, not `crate`/`self`/
/// `super`.
/// Operation: lookup.
fn is_module_segment(segment: &str) -> bool {
    !PATH_ROOTS.contains(&segment)
}

/// A qualified name as a call writes it: `OT::Context::new` for
/// `OT::Context<'a>::new`, `m::G::a` for `m::G<'<'>::a` (a bracket in a
/// `char` literal opens nothing, the `>` of an arrow `fn() -> C` closes
/// nothing).
/// Operation: a scan that drops what angle brackets hold, own call in a
/// closure.
pub(crate) fn without_generics(name: &str) -> String {
    let literal_end = |at: usize| path_segments::char_literal_end(name, at);
    let mut depth = 0usize;
    let mut kept = String::new();
    let mut literal_until = 0;
    for (at, c) in name.char_indices() {
        if at >= literal_until {
            if let Some(end) = literal_end(at) {
                literal_until = end;
            }
        }
        let in_literal = at < literal_until;
        let arrow = at > 0 && name.as_bytes()[at - 1] == b'-';
        let open = c == '<' && !in_literal;
        let close = c == '>' && !in_literal && !arrow;
        depth += usize::from(open);
        if depth == 0 && c != ' ' {
            kept.push(c);
        }
        depth = depth.saturating_sub(usize::from(close));
    }
    kept
}

/// The root a file no crate root reaches stands in: its own, marked as
/// unknown (`?file`), so it is a crate of its own for what it declares, and
/// may be any crate's module for what it imports.
const UNPLACED: char = '?';

/// Whether `root` stands for a file the module tree does not reach.
/// Operation: prefix test.
pub(crate) fn is_unplaced(root: &str) -> bool {
    root.starts_with(UNPLACED)
}

/// The modules `f` stands in: each module its file is (one per crate root
/// that mounts it; a file no root reaches, such as an example or a module a
/// macro declares, is `UNPLACED`), with the inline modules its qualified
/// name has before its type and name.
/// Operation: name slicing, map over the file's modules.
pub(crate) fn modules_of(f: &FunctionAnalysis, places: &ModulePlaces) -> Vec<Module> {
    let qualified = without_generics(&f.qualified_name);
    let mut inline: Vec<&str> = qualified.split("::").collect();
    let own = 1 + usize::from(f.parent_type.is_some());
    inline.truncate(inline.len().saturating_sub(own));
    let alone = || vec![(format!("{UNPLACED}{}", f.file), Vec::new())];
    let files = places.files.get(&f.file).cloned().unwrap_or_else(alone);
    files
        .into_iter()
        .map(|(root, mut path)| {
            path.extend(inline.iter().map(|s| s.to_string()));
            (root, path)
        })
        .collect()
}

/// The module a call's path starts from: the crate root after `crate::`, a
/// parent after each `super::`, else the caller's own (`own`).
/// Operation: prefix walk.
pub(crate) fn anchor(call: &str, own: &Module) -> Module {
    let (root, mut base) = own.clone();
    let mut rest = call;
    loop {
        if let Some(after) = rest.strip_prefix("crate::") {
            base.clear();
            rest = after;
        } else if let Some(after) = rest.strip_prefix("super::") {
            base.pop();
            rest = after;
        } else if let Some(after) = rest.strip_prefix("self::") {
            rest = after;
        } else {
            return (root, base);
        }
    }
}

/// The module segments of `cut`, without `crate`/`self`/`super`.
/// Operation: filter + map.
pub(crate) fn module_segments(cut: &[&str]) -> Vec<String> {
    let modules = cut.iter().filter(|c| is_module_segment(c));
    modules.map(|c| c.to_string()).collect()
}

/// The module `call` names from the caller's module `own`, with the module
/// segments `cut` off in front of what it reaches.
/// Operation: extend the anchored path, own calls in closures.
pub(crate) fn named_module(call: &str, own: &Module, cut: &[&str]) -> Module {
    let start = |call: &str| anchor(call, own);
    let segments = |cut: &[&str]| module_segments(cut);
    let (root, mut path) = start(call);
    path.extend(segments(cut));
    (root, path)
}

/// Whether `call` (spelled `spelled`) is a free function a module of the
/// caller's crate gives from outside the workspace: an `extern` function or
/// a re-export of `std` or another crate (`ffi::abs`, `compat::max`, a bare
/// `abs()` beside a module-level `extern` block).
/// Operation: path split + set lookups.
pub(crate) fn names_a_foreign_function(
    call: &str,
    spelled: &str,
    caller: &[Module],
    places: &ModulePlaces,
) -> bool {
    let segments: Vec<&str> = spelled.split("::").collect();
    let Some((name, front)) = segments.split_last() else {
        return false;
    };
    let typed = front.iter().any(|s| s.starts_with(char::is_uppercase));
    if typed || name.starts_with('.') {
        return false;
    }
    caller.iter().any(|own| {
        let module = named_module(call, own, front);
        places.foreign.contains(&(module, name.to_string()))
    })
}
