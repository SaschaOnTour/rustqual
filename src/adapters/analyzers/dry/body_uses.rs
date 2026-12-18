//! What each body of code uses — a function's, a test's, a `static`'s: the
//! same walk that answers for the whole workspace, kept apart per body. From
//! that come TQ-002's answer for each test and the call graph TQ-003 follows.

use std::collections::{HashMap, HashSet};

use super::call_targets::CallTargetCollector;
use super::function_uses::FunctionUses;
use super::implicit_uses::{input_of, type_node};
use super::macro_input::Surroundings;
use super::split_names::{ContextRefs, SplitCollector, SplitNames};
use crate::adapters::shared::cfg_test::has_test_attr;
use crate::adapters::shared::macro_declarations::declared_names;

/// What using a name leads to: what the body of that function uses, or the
/// initialiser of that `static`. Keyed by bare name, like every other set; a
/// type by its `type_node`, all test code by `TEST_CODE`. Each name leads to a
/// node of the body, which holds the uses: an item macro may declare thousands
/// of names, each using everything the macro is given.
pub(crate) type CallGraph = HashMap<String, Vec<String>>;

/// The node that leads to what code only tests have uses.
pub(crate) const TEST_CODE: &str = "test code";

/// What one test function uses.
pub(crate) struct TestUses {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) name: String,
    /// Functions and methods, however sure the use is. A method's name says
    /// nothing about its receiver.
    pub(crate) functions: HashSet<String>,
    /// Types built, matched on, or named as a type or in front of `::`.
    pub(crate) types: HashSet<String>,
}

/// What the walk kept for one body; aliases are resolved at its end.
pub(super) struct BodyRecord {
    /// The names that lead here: the function's, or that of each `static` a
    /// macro declares.
    owners: Vec<String>,
    /// Functions and methods, however sure the use is, in any build.
    functions: HashSet<String>,
    heads: HashSet<String>,
    types: HashSet<String>,
    /// Read for the graph alone.
    leads: HashSet<String>,
    /// For a test: where it is.
    test: Option<TestSite>,
}

struct TestSite {
    file: String,
    line: usize,
    name: String,
}

/// A `macro_rules!` definition. What its body uses is used where the macro is
/// invoked, which is known only after the walk.
pub(super) struct Definition {
    /// `name!`, as an invocation is recorded — see `invocation_of`.
    invoked_as: String,
    /// `#[macro_export]`: code outside the workspace may invoke it.
    exported: bool,
    sets: Sets,
}

/// How an invocation of the workspace's macro `name` is recorded among the
/// functions used. No function can be called that.
/// Trivial: one format.
pub(super) fn invocation_of(name: impl std::fmt::Display) -> String {
    format!("{name}!")
}

/// The sets one walk fills.
#[derive(Default)]
pub(super) struct Sets {
    calls: SplitNames,
    values: SplitNames,
    possible: SplitNames,
    types: HashSet<String>,
    leads: HashSet<String>,
}

impl Sets {
    /// Operation: two unions over the sets, own calls in closures.
    fn record(&self, mut owners: Vec<String>, test: Option<TestSite>) -> BodyRecord {
        owners.extend(self.calls.in_test.then(|| TEST_CODE.to_string()));
        let all = |set: fn(&SplitNames) -> &ContextRefs| {
            let sets = [&self.calls, &self.values, &self.possible].into_iter();
            let refs = sets.map(set);
            refs.flat_map(|refs| refs.production.iter().chain(&refs.tests))
                .cloned()
                .collect()
        };
        BodyRecord {
            owners,
            functions: all(|names| &names.refs),
            heads: all(|names| &names.heads),
            types: self.types.clone(),
            leads: self.leads.clone(),
            test,
        }
    }
}

/// The file a test is in is where its record says it is.
impl SplitCollector for CallTargetCollector {
    fn names(&mut self) -> &mut SplitNames {
        &mut self.names
    }

    fn enter_file(&mut self, path: &str) {
        self.file = path.to_string();
    }
}

impl CallTargetCollector {
    /// Operation: five swaps, no own calls.
    fn swap_sets(&mut self, other: &mut Sets) {
        std::mem::swap(&mut self.names, &mut other.calls);
        std::mem::swap(&mut self.values, &mut other.values);
        std::mem::swap(&mut self.possible, &mut other.possible);
        std::mem::swap(&mut self.types, &mut other.types);
        std::mem::swap(&mut self.leads, &mut other.leads);
    }

    /// Walk a function with `inner`, keeping what it uses for itself as well.
    /// Integration: one of two walks.
    pub(super) fn of_one_fn(&mut self, node: &syn::ItemFn, inner: impl FnOnce(&mut Self)) {
        // A test written inside a macro may not be one.
        if has_test_attr(&node.attrs) && self.surroundings == Surroundings::Code {
            self.of_one_test(&node.sig.ident, inner);
        } else {
            self.of_one_body(vec![node.sig.ident.to_string()], inner);
        }
    }

    /// Walk a body, its uses also being those of the code around it.
    /// Operation: the recorded walk, then a union; own calls in closures.
    pub(super) fn of_one_body(&mut self, owners: Vec<String>, inner: impl FnOnce(&mut Self)) {
        let record = |v: &mut Self, sets: &Sets| v.bodies.push(sets.record(owners, None));
        let own = self.in_own_sets(inner);
        record(self, &own);
        self.absorb_sets(own);
    }

    /// Walk the test `name` into sets of its own, then add them to the rest —
    /// not to a test around it, which does not run what it declares.
    /// Operation: the recorded walk, own calls in closures.
    fn of_one_test(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        let outer = self.nested.replace(Vec::new());
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let own = walk(self);
        let mut done = std::mem::replace(&mut self.nested, outer).unwrap_or_default();
        let site = TestSite {
            file: self.file.clone(),
            line: name.span().start().line,
            name: name.to_string(),
        };
        let record = |own: &Sets| own.record(Vec::new(), Some(site));
        self.bodies.push(record(&own));
        done.push(own);
        match &mut self.nested {
            Some(nested) => nested.extend(done),
            None => done.into_iter().for_each(|sets| self.absorb_sets(sets)),
        }
    }

    /// What `inner` adds, in fresh sets.
    /// Integration: sets swapped around the walk.
    fn in_own_sets(&mut self, inner: impl FnOnce(&mut Self)) -> Sets {
        let mut own = Sets::default();
        own.calls.in_test = self.names.in_test;
        self.swap_sets(&mut own);
        inner(self);
        self.swap_sets(&mut own);
        own
    }

    /// Walk the definition of the macro `name` into sets of its own. For the
    /// graph, invoking it or using what it declares leads to every name in its
    /// body: there a name too many only silences.
    /// Operation: the recorded walk, own calls in closures.
    pub(super) fn of_one_definition(
        &mut self,
        node: &syn::ItemMacro,
        name: &syn::Ident,
        inner: impl FnOnce(&mut Self),
    ) {
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let sets = walk(self);
        let named = self.macro_reach.get(&name.to_string());
        let named: HashSet<String> = named.into_iter().flatten().cloned().collect();
        let invoked_as = invocation_of(name);
        let mut owners = declared_names(&node.mac.tokens);
        owners.push(invoked_as.clone());
        self.bodies.push(BodyRecord {
            owners,
            functions: named.clone(),
            heads: named,
            types: HashSet::new(),
            leads: HashSet::from([input_of(name)]),
            test: None,
        });
        self.definitions.push(Definition {
            invoked_as,
            exported: node.attrs.iter().any(|a| a.path().is_ident("macro_export")),
            sets,
        });
    }

    /// Add what the macro bodies use: as it stands for a macro production
    /// invokes, directly or through another one; as possible uses for the rest,
    /// which may still be invoked where the walk cannot see it.
    /// Operation: fixpoint over the definitions, own calls in closures.
    pub(super) fn settle_definitions(&mut self) {
        let mut open = std::mem::take(&mut self.definitions);
        let absorb = |v: &mut Self, sets: Sets| v.absorb_sets(sets);
        loop {
            let invoked = &self.names.refs.production;
            let runs = |d: &Definition| d.exported || invoked.contains(&d.invoked_as);
            let (run, rest): (Vec<_>, Vec<_>) = open.into_iter().partition(runs);
            open = rest;
            if run.is_empty() {
                break;
            }
            run.into_iter().for_each(|d| absorb(self, d.sets));
        }
        for mut definition in open {
            // What a `use` in the body binds is no use of anything yet.
            let uses = std::mem::take(&mut definition.sets.calls.uses);
            self.names.uses.production.extend(uses.production);
            self.names.uses.tests.extend(uses.tests);
            // No `values`: inside a macro a mere name is a possible use already.
            self.possible.absorb(definition.sets.calls);
            self.possible.absorb(definition.sets.possible);
        }
    }

    /// Operation: five unions, no own calls.
    fn absorb_sets(&mut self, sets: Sets) {
        self.leads.extend(sets.leads);
        self.types.extend(sets.types);
        self.names.absorb(sets.calls);
        self.values.absorb(sets.values);
        self.possible.absorb(sets.possible);
    }

    /// Remember the type a path names: its last segment if `itself` (a type, or
    /// a value built or taken apart), and what stands in front of it. What
    /// `stringify!` spells names nothing.
    /// Operation: segment selection, no own calls.
    pub(super) fn mention_type(&mut self, path: &syn::Path, itself: bool) {
        let spelled = self.surroundings == Surroundings::Spelled;
        if !spelled && !self.declared.leads_to_std(path) {
            let skipped = usize::from(!itself);
            let named = path.segments.iter().rev().skip(skipped);
            let named = named.take(2 - skipped);
            self.types.extend(named.map(|s| s.ident.to_string()));
        }
    }
}

impl FunctionUses {
    /// What each body uses, with what the imports imply resolved — the original
    /// behind an alias, the enum behind an imported variant: the call graph,
    /// and each test on its own.
    /// Operation: a walk along the implications per body.
    pub(crate) fn by_body(&mut self) -> (CallGraph, Vec<TestUses>) {
        let implied = self.calls.uses.implications(&self.enums);
        let mut behind: HashMap<String, Vec<String>> = HashMap::new();
        for (name, implied) in implied.production.into_iter().chain(implied.tests) {
            behind.entry(name).or_default().push(implied);
        }
        let node_of = |name: &String| type_node(name);
        let mut graph = CallGraph::new();
        let mut tests = Vec::new();
        for (at, body) in std::mem::take(&mut self.bodies).into_iter().enumerate() {
            let mut open: Vec<&String> = body.heads.iter().chain(&body.types).collect();
            let mut reached = HashSet::new();
            while let Some(name) = open.pop() {
                let next = behind.get(name).into_iter().flatten();
                open.extend(next.filter(|name| reached.insert(*name)));
            }
            let mut functions = body.functions;
            functions.extend(reached.into_iter().cloned());
            // `R` and `R(1)` build a type and stand where a function would.
            let built = functions
                .iter()
                .filter(|n| n.starts_with(char::is_uppercase));
            let types = body.types.iter().chain(built);
            let mut leads: HashSet<String> = types.map(node_of).collect();
            leads.extend(body.leads);
            let node = format!("body {at}");
            for owner in body.owners {
                graph.entry(owner).or_default().push(node.clone());
            }
            graph.insert(node, functions.iter().cloned().chain(leads).collect());
            tests.extend(body.test.map(|site| TestUses {
                file: site.file,
                line: site.line,
                name: site.name,
                functions,
                types: body.types,
            }));
        }
        (graph, tests)
    }
}
