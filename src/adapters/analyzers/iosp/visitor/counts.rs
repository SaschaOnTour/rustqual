//! What the walk counts for the error-handling check and as logic, and what
//! it leaves out.

use super::BodyVisitor;
use crate::adapters::analyzers::iosp::types::LogicOccurrence;

/// A part for tests alone (a statement, an expression, an arm, a field): what the
/// rules for tests exempt is not counted, `unwrap` and magic numbers, and neither
/// is its logic or its own calls, nor what its imports make of a call, nor
/// the values it binds, since IOSP judges what production runs. The
/// rest is, `unsafe` and the complexity too.
/// Operation: walk, then the counts put back, no own calls.
pub(super) fn walk_test_only<'a>(v: &mut BodyVisitor<'a>, walk: impl FnOnce(&mut BodyVisitor<'a>)) {
    let counts = (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count);
    let lengths = (v.magic_numbers.len(), v.logic.len(), v.own_calls.len());
    let paths = (v.call_paths.len(), v.trait_calls.len());
    let bound = v.visible.last().map_or(0, Vec::len);
    walk(v);
    (v.unwrap_count, v.expect_count, v.panic_count, v.todo_count) = counts;
    v.magic_numbers.truncate(lengths.0);
    v.logic.truncate(lengths.1);
    v.logic_at.truncate(lengths.1);
    v.own_calls.truncate(lengths.2);
    v.call_paths.truncate(paths.0);
    v.trait_calls.truncate(paths.1);
    // What a test-only `let` binds is no value of production code after it.
    if let Some(scope) = v.visible.last_mut() {
        scope.truncate(bound);
    }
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

impl BodyVisitor<'_> {
    /// Record a logic occurrence, respecting closure depth in lenient mode.
    /// Operation: contains logic (if, &&) but no own calls.
    /// `evaluated` is where its evaluation starts, `span` where it is shown.
    pub(super) fn record_logic(
        &mut self,
        kind: &str,
        span: proc_macro2::Span,
        evaluated: proc_macro2::Span,
    ) {
        if !self.config.strict_closures && self.closure_depth > 0 {
            return;
        }
        if self.in_for_iter {
            return;
        }
        // Async blocks are treated like closures in lenient mode
        if self.async_block_depth > 0 && !self.config.strict_closures {
            return;
        }
        self.logic.push(LogicOccurrence {
            kind: kind.to_string(),
            line: span.start().line,
        });
        let at = evaluated.start();
        self.logic_at.push((at.line, at.column));
    }
}
