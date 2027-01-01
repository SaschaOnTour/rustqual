//! What is known about the use of functions, kept by how sure it is. Every
//! reader takes as much as it can afford: a wrong name hides a finding from
//! DRY-002, but makes TQ-003 and the marker check invent one.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::body_uses::{BodyRecord, CallGraph, Sets, TestUses};
use super::call_kinds::{keyed, CallKind};
use super::call_targets::CallTargetCollector;
use super::components::collect_components;
use super::liveness::ReferenceGraph;
use super::macro_reach::collect_macro_bodies;
use super::own_macros::OwnMacros;
use super::split_names::collect_split;
use super::split_names::{ContextRefs, SplitNames};
use super::use_bindings::DeclaredNames;

/// Collect every use of a function from all parsed files, separated into
/// production and test contexts.
/// Integration: pre-passes, then the walk.
pub(crate) fn collect_function_uses(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
    helper_files: &HashSet<String>,
    declared: &Rc<DeclaredNames>,
) -> FunctionUses {
    let mut collector = CallTargetCollector {
        helper_files: helper_files.clone(),
        own_macros: OwnMacros::of(collect_macro_bodies(parsed), &declared.renames),
        declared: Rc::clone(declared),
        components: collect_components(parsed, cfg_test_files),
        ..Default::default()
    };
    collector.names = collect_split(parsed, cfg_test_files, &mut collector);
    let mut graph = collector.graph_of_functions();
    collector.settle_definitions();
    // The renames of every body, a helper's and a test's local function's
    // included, whose uses are kept apart (`inside_tests`).
    for apart in [
        &collector.inside_tests.calls,
        &collector.test_functions.calls,
    ] {
        let (uses, blocks) = (apart.uses.clone(), apart.block_renames.clone());
        collector.names.uses.record(false, uses.production);
        collector.names.uses.record(true, uses.tests);
        collector
            .names
            .block_renames
            .record(false, blocks.production);
        collector.names.block_renames.record(true, blocks.tests);
    }
    graph.implied = collector.names.all_renames();
    FunctionUses {
        graph,
        calls: collector.names,
        values: collector.values,
        possible: collector.possible,
        bodies: collector.bodies,
        inside_tests: collector.inside_tests,
        test_functions: collector.test_functions,
        declared: collector.declared,
    }
}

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
    /// What the functions declared in a body of test code use: a use, but
    /// no test's own (see `UsedFunctions::reached_by_tests`).
    pub(super) inside_tests: Sets,
    /// What the functions of test code that are no test use: a use, but a
    /// start for TQ-003 only through their node (`test_function_node`).
    pub(super) test_functions: Sets,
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
    /// What test code itself uses, however sure, widened likewise: `any`'s
    /// test side without what a function declared in a test uses, which a
    /// test reaches only by calling that function (an edge of `call_graph`),
    /// and without what a function of test code that is no test uses, which
    /// is reached through its node (`test_function_node`).
    pub(crate) reached_by_tests: HashSet<String>,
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
        // What a function declared in a test calls is no test's own use: it
        // says nothing about the kinds of the names the tests use (R4-03).
        let mut kinds = self.calls.kinds.clone();
        kinds.absorb(&self.values.kinds);
        kinds.absorb(&self.possible.kinds);
        kinds.carry_through(&self.calls.uses.renames());
        let reached_by_tests = self.used_by_tests();
        UsedFunctions {
            called_keys,
            test_kinds: kinds.tests,
            certain: self.certain_in_production(),
            reached_by_tests,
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
        let inside = std::mem::take(&mut self.inside_tests);
        let apart = std::mem::take(&mut self.test_functions);
        self.calls.absorb(apart.calls);
        self.calls.absorb(apart.values);
        self.calls.absorb(apart.possible);
        self.calls.absorb(self.values);
        self.calls.absorb(self.possible);
        self.calls.absorb(inside.calls);
        self.calls.absorb(inside.values);
        self.calls.absorb(inside.possible);
        self.calls.widened()
    }

    /// What test code uses itself, however sure, widened by the renames of
    /// modules and files: a block's was resolved where it stands.
    /// Operation: merge of copies, then widen.
    fn used_by_tests(&self) -> HashSet<String> {
        let mut all = self.calls.clone();
        all.absorb(self.values.clone());
        all.absorb(self.possible.clone());
        all.widened_by_modules().tests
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
