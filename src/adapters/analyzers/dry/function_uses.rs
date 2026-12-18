//! What is known about the use of functions, kept by how sure it is. Every
//! reader takes as much as it can afford: a wrong name hides a finding from
//! DRY-002, but makes TQ-003 and the marker check invent one.

use std::collections::HashSet;

use super::split_names::{ContextRefs, SplitNames};
use super::test_uses::TestRecord;
use super::use_bindings::EnumVariants;

/// How the workspace uses its functions, by how sure that is.
pub(crate) struct FunctionUses {
    /// Called, or handed on as an argument or a field — what TQ-003 takes as
    /// "production calls it".
    pub(crate) calls: SplitNames,
    /// Used as a value. A use for DRY-002 and the marker check. Not a call:
    /// TQ-003 follows calls from the tests, and no call leads through a
    /// `static` table, so it would report a function the tests do run.
    pub(crate) values: SplitNames,
    /// Named inside a macro, where it may be a use or only spelled. It may
    /// silence a finding; it must never cause one.
    pub(crate) possible: SplitNames,
    /// The same for each test on its own — see `by_test`.
    pub(super) tests: Vec<TestRecord>,
    /// The enums of the workspace, whose variants a `use` may import.
    pub(super) enums: EnumVariants,
}

impl FunctionUses {
    /// Every use however sure, with what each `use` implies resolved — for a
    /// reader an extra name can only silence.
    /// Integration: merge, then widen.
    pub(crate) fn any(mut self) -> ContextRefs {
        self.calls.absorb(self.values);
        self.calls.absorb(self.possible);
        self.calls.widened()
    }

    /// What production certainly uses, called or as a value.
    /// Operation: set union, no own calls.
    pub(crate) fn certain_in_production(&self) -> HashSet<String> {
        let (calls, values) = (&self.calls.refs, &self.values.refs);
        calls
            .production
            .union(&values.production)
            .cloned()
            .collect()
    }
}
