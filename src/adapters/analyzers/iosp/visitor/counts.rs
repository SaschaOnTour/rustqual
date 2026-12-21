//! What the walk counts for the error-handling check, and what it leaves out.

use super::BodyVisitor;

/// A part for tests alone (a statement, an expression, an arm, a field): what the
/// rules for tests exempt is not counted, `unwrap` and magic numbers. The rest is,
/// `unsafe` too.
/// Operation: walk, then the counts put back, no own calls.
pub(super) fn walk_test_only<'a>(v: &mut BodyVisitor<'a>, walk: impl FnOnce(&mut BodyVisitor<'a>)) {
    let counts = (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count);
    let magic_numbers = v.magic_numbers.len();
    walk(v);
    (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count) = counts;
    v.magic_numbers.truncate(magic_numbers);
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
