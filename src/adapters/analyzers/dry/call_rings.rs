//! Functions that only call each other. Each has a caller, so asking whether a
//! name is called at all finds none of them (#56).
//!
//! Every use is kept with the function whose body makes it; the rest are the
//! roots. A function nothing calls counts as a root too: it is reported itself,
//! and what it calls is the next question, not the same one.

use std::collections::{HashMap, HashSet};

use super::body_uses::Sets;
use super::call_targets::CallTargetCollector;
use super::liveness::{self, ReferenceGraph};
use super::macro_input::Surroundings;
use super::split_names::ContextRefs;
use super::usage::Usage;
use crate::adapters::shared::declared_function::DeclaredFunction;

/// What the functions use: each on its own, and all of them together.
#[derive(Default)]
pub(super) struct ByFunction {
    graph: ReferenceGraph,
    together: Sets,
}

impl ByFunction {
    /// A trait method without a body is no function of its own, but a call of
    /// its name may mean it. So nothing is known of another one of that name.
    /// Operation: one condition, own call in the closure.
    pub(super) fn share_with(&mut self, node: &syn::TraitItemFn) {
        let root = |graph: &mut ReferenceGraph, name| graph.add(None, false, name);
        if node.default.is_none() {
            root(&mut self.graph, node.sig.ident.to_string());
        }
    }
}

impl Sets {
    /// Operation: iteration, own calls in the closure.
    fn add_to(&self, graph: &mut ReferenceGraph, owner: Option<&str>) {
        let sets = [&self.calls, &self.values, &self.possible, &self.handed];
        sets.into_iter()
            .for_each(|names| graph.add_all(owner, names));
    }
}

impl CallTargetCollector {
    /// Walk the function `name`, its uses being its own. Only of a function
    /// written out in production code or in a helper file is it known here
    /// what becomes of it: one in a macro's input or in another body belongs
    /// to what is around it, one of test code keeps its own apart
    /// (`ring_node`). What a helper uses seeds no test: a test reaches it by
    /// calling the helper (`inside_tests`).
    /// Operation: one condition around the walk, own calls in closures.
    pub(super) fn of_function(&mut self, name: &syn::Ident, walk: impl FnOnce(&mut Self)) {
        let in_tests = self.names.in_test && !self.in_helper;
        if self.in_body || in_tests || self.surroundings != Surroundings::Code {
            walk(self);
            return;
        }
        let collect = |v: &mut Self| v.in_own_sets(walk);
        let keep =
            |own: &Sets, graph: &mut ReferenceGraph| own.add_to(graph, Some(&name.to_string()));
        let own = collect(self);
        keep(&own, &mut self.by_function.graph);
        match self.in_helper {
            true => self.inside_tests.absorb(own),
            false => self.by_function.together.absorb(own),
        }
    }

    /// Add what `sets` use as roots of the graph: they belong to no function
    /// it holds.
    /// Operation: delegation.
    pub(super) fn root(&mut self, sets: &Sets) {
        sets.add_to(&mut self.by_function.graph, None);
    }

    /// Add what `sets` use as the uses of the function `name` of test code:
    /// a test or what may run unseen leads to it, and nothing else does.
    /// Operation: delegation.
    pub(super) fn ring_node(&mut self, sets: &Sets, name: &str) {
        sets.add_to(&mut self.by_function.graph, Some(name));
    }

    /// The graph of the functions walked. What the rest of the code uses are its
    /// roots, a macro's body included; then the uses are put together.
    /// Operation: merges, own calls in closures.
    pub(super) fn graph_of_functions(&mut self) -> ReferenceGraph {
        let ByFunction {
            mut graph,
            together,
        } = std::mem::take(&mut self.by_function);
        for names in [&self.names, &self.values, &self.possible, &self.handed] {
            graph.add_all(None, names);
        }
        let add = |sets: &Sets| sets.add_to(&mut graph, None);
        self.definitions.iter().map(|d| &d.sets).for_each(add);
        self.absorb_sets(together);
        graph
    }
}

/// The functions whose production callers are all in a ring of their own. Of one
/// with functions that can be named from outside the crate, only those: they may
/// have a caller there, and while that is open the others are in use.
pub(crate) struct CallRings {
    names: HashSet<String>,
    /// What tests reach.
    tested: HashSet<String>,
    /// What can be named from outside the crate.
    outside: HashSet<String>,
}

impl CallRings {
    /// The rings among the declared functions for which `judged` holds. A name
    /// two functions have is not judged: `Term::hide` calling `sys::hide` would
    /// look like one that calls itself. A function of test code or of a helper
    /// file (`[tests] helper_paths`) is judged by what the tests use as well:
    /// what it uses counts for them, so one calling itself would be its own
    /// user.
    /// Operation: candidate selection, own calls in closures.
    pub(crate) fn among(usage: &Usage<'_>, judged: impl Fn(&DeclaredFunction) -> bool) -> Self {
        let (declared, used) = (usage.functions(), usage.used_functions());
        let mut declarations: HashMap<&str, usize> = HashMap::new();
        for function in declared {
            *declarations.entry(&function.name).or_default() += 1;
        }
        let helper_files = usage.helper_files();
        let of_tests = |d: &DeclaredFunction| d.is_test || helper_files.contains(&d.file);
        let is_used = |d: &DeclaredFunction| {
            let by_tests = of_tests(d) && used.any.tests.contains(&d.name);
            used.any.production.contains(&d.name) || by_tests
        };
        let is_open =
            |d: &&DeclaredFunction| judged(d) && declarations[d.name.as_str()] == 1 && is_used(d);
        let open: Vec<&DeclaredFunction> = declared.iter().filter(is_open).collect();
        let candidates: HashSet<String> = open.iter().map(|d| d.name.clone()).collect();
        let in_tests = open.iter().filter(|d| of_tests(d));
        let helpers: HashSet<String> = in_tests.map(|d| d.name.clone()).collect();
        let find = |graph: &ReferenceGraph| {
            let tested = liveness::resolve(graph, &candidates, &HashSet::new()).tests;
            (liveness::rings_with(graph, &candidates, &helpers), tested)
        };
        let (rings, tested) = find(&used.graph);
        let outside = || {
            let reach = usage.reach();
            let named =
                |d: &&DeclaredFunction| d.is_pub && reach.is_externally_reachable(&d.file, &d.name);
            let named = declared.iter().filter(named);
            named.map(|d| d.name.clone()).collect()
        };
        let outside: HashSet<String> = match rings.is_empty() {
            true => HashSet::new(),
            false => outside(),
        };
        let reported = |ring: HashSet<String>| match ring.is_disjoint(&outside) {
            true => ring,
            false => ring.intersection(&outside).cloned().collect(),
        };
        let names = rings.into_iter().flat_map(reported).collect();
        Self {
            names,
            tested,
            outside,
        }
    }

    /// Operation: lookup, no own calls.
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Whether a caller outside the crate could be what `name` is there for.
    /// Operation: lookup, no own calls.
    pub(crate) fn may_have_a_caller_outside(&self, name: &str) -> bool {
        self.outside.contains(name)
    }

    /// The marker to offer for `name` besides `qual:test_helper`. What is in no
    /// ring gets it unchecked.
    /// Operation: two lookups, no own calls.
    pub(crate) fn api_marker_for(&self, name: &str) -> &'static str {
        match self.names.contains(name) && !self.outside.contains(name) {
            true => "",
            false => "// qual:api (public API) or ",
        }
    }

    /// The names of `used` that are called from outside a ring.
    /// Operation: one filter, no own calls.
    pub(crate) fn beyond(&self, used: HashSet<String>) -> HashSet<String> {
        let in_ring = |name: &String| {
            name.rsplit("::")
                .next()
                .is_some_and(|n| self.names.contains(n))
        };
        used.into_iter().filter(|name| !in_ring(name)).collect()
    }

    /// Take out of `used` what is only used in a ring, unless a test is behind
    /// it.
    /// Operation: two filters and a union, own call in the closure.
    pub(crate) fn take_out_of(&self, used: &mut ContextRefs) {
        let beyond = |names: &mut HashSet<String>| self.beyond(std::mem::take(names));
        used.production = beyond(&mut used.production);
        used.tests = beyond(&mut used.tests);
        let entered = self.names.intersection(&self.tested);
        used.tests.extend(entered.cloned());
    }
}
