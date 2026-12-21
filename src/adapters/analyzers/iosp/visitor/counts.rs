//! What the walk counts for the error-handling check, and what it leaves out.

use super::BodyVisitor;

/// A part for tests alone (a statement, an expression, an arm, a field): what the
/// rules for tests exempt is not counted, `unwrap` and magic numbers, and neither
/// is its logic or its own calls, since IOSP judges what production runs. The
/// rest is, `unsafe` and the complexity too.
/// Operation: walk, then the counts put back, no own calls.
pub(super) fn walk_test_only<'a>(v: &mut BodyVisitor<'a>, walk: impl FnOnce(&mut BodyVisitor<'a>)) {
    let counts = (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count);
    let lengths = (v.magic_numbers.len(), v.logic.len(), v.own_calls.len());
    walk(v);
    (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count) = counts;
    v.magic_numbers.truncate(lengths.0);
    v.logic.truncate(lengths.1);
    v.own_calls.truncate(lengths.2);
}

/// `panic!`, `todo!` and the like: error-handling counts.
/// Operation: macro-name match + count.
pub(super) fn count_panic(v: &mut BodyVisitor<'_>, mac: &syn::Macro) {
    let macro_name = mac.path.segments.last().map(|s| s.ident.to_string());
    match macro_name.as_deref() {
        Some("panic") | Some("unreachable") => v.panic_count += 1,
        Some("todo") | Some("unimplemented") => v.todo_count += 1,
        _ => {}
    }
}
