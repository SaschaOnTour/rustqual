//! What is known about the use of functions, kept by how sure it is. Every
//! reader takes as much as it can afford: a wrong name hides a finding from
//! DRY-002, but makes TQ-003 and the marker check invent one.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::body_uses::{BodyRecord, CallGraph, TestUses};
use super::call_kinds::{keyed, CallKind};
use super::liveness::ReferenceGraph;
use super::split_names::{ContextRefs, SplitNames};
use super::use_bindings::DeclaredNames;

/// How the workspace uses its functions, by how sure that is.
pub(crate) struct FunctionUses {
    /// Called, or handed on as an argument or a field — what TQ-003 takes as
    /// "production calls it".
    pub(crate) calls: SplitNames,
    /// Used as a value. A use for DRY-002 and the marker check. Not a call:
    /// whether production ever runs it is open, so TQ-003 asks for no test.
    pub(crate) values: SplitNames,
    /// Named inside a macro, where it may be a use or only spelled. It may
    /// silence a finding; it must never cause one.
    pub(crate) possible: SplitNames,
    /// The same for each body on its own — see `by_body`.
    pub(super) bodies: Vec<BodyRecord>,
    /// Which function uses which — see `call_rings`.
    pub(crate) graph: ReferenceGraph,
    /// With the enums of the workspace, whose variants a `use` may import.
    pub(super) declared: Rc<DeclaredNames>,
}

/// The same, as its readers take it.
pub(crate) struct UsedFunctions {
    /// What production calls, literally, each name under its key (see
    /// `call_kinds`): for TQ-003 an extra name would invent a finding, so no
    /// value use, no alias implication, nothing a macro may merely spell, and
    /// no method call for a free function.
    pub(crate) called_keys: HashSet<String>,
    /// What production certainly uses, called or as a value.
    pub(crate) certain: HashSet<String>,
    /// Every use however sure, with what each `use` implies resolved.
    pub(crate) any: ContextRefs,
    /// What the uses in test code say about what each name runs.
    pub(crate) test_kinds: HashMap<String, CallKind>,
    /// Which function uses which, resolved likewise — see `call_rings`.
    pub(crate) graph: ReferenceGraph,
    /// What each body leads to, and each test.
    pub(crate) call_graph: CallGraph,
    pub(crate) tests: Vec<TestUses>,
}

impl FunctionUses {
    /// Integration: each reader's part in turn.
    pub(super) fn settled(mut self) -> UsedFunctions {
        let (call_graph, tests) = self.by_body();
        let mut graph = std::mem::take(&mut self.graph);
        graph.widen();
        let production = &self.calls.kinds.production;
        let called_keys = keyed(&self.calls.refs.production, production);
        let mut kinds = self.calls.kinds.clone();
        kinds.absorb(&self.values.kinds);
        kinds.absorb(&self.possible.kinds);
        kinds.carry_through(&self.calls.uses.renames());
        UsedFunctions {
            called_keys,
            test_kinds: kinds.tests,
            certain: self.certain_in_production(),
            any: self.any(),
            graph,
            call_graph,
            tests,
        }
    }

    /// Every use however sure, with what each `use` implies resolved — for a
    /// reader an extra name can only silence.
    /// Integration: merge, then widen.
    fn any(mut self) -> ContextRefs {
        self.calls.absorb(self.values);
        self.calls.absorb(self.possible);
        self.calls.widened()
    }

    /// What production certainly uses, called or as a value.
    /// Operation: set union, no own calls.
    fn certain_in_production(&self) -> HashSet<String> {
        let (calls, values) = (&self.calls.refs, &self.values.refs);
        calls
            .production
            .union(&values.production)
            .cloned()
            .collect()
    }
}
