//! What each body of code uses — a function's, a test's, a `static`'s: the
//! same walk that answers for the whole workspace, kept apart per body. From
//! that come TQ-002's answer for each test and the call graph TQ-003 follows.

use super::call_kinds::{answering_both, carry, free_key, key, CallKind, ContextKinds};
use std::collections::{HashMap, HashSet};

use super::call_targets::CallTargetCollector;
use super::function_uses::FunctionUses;
use super::implicit_uses::{input_of, type_node};
use super::macro_input::{definition_pieces, Surroundings};
use super::split_names::{ContextRefs, SplitCollector, SplitNames};
use crate::adapters::shared::cfg_test::has_test_attr;
use crate::adapters::shared::fragment_match::SUBSTITUTE;
use crate::adapters::shared::macro_declarations::declared_names;
use crate::adapters::shared::macro_tokens;

/// What using a name leads to: what the body of that function uses, or the
/// initialiser of that `static`. Keyed by bare name, like every other set; a
/// type by its `type_node`, all test code by `TEST_CODE`. Each name leads to a
/// node of the body, which holds the uses: an item macro may declare thousands
/// of names, each using everything the macro is given.
pub(crate) type CallGraph = HashMap<String, Vec<String>>;

/// The node that leads to what code only tests have uses.
pub(crate) const TEST_CODE: &str = "test code";

/// The node that leads to nothing but stands for production: an item an own
/// macro writes there has no declaration to be found by.
pub(crate) const WRITTEN_ITEM: &str = "item a macro writes";

/// What one test function uses.
pub(crate) struct TestUses {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// 0-based column of the test's name: with file and line its identity.
    pub(crate) column: usize,
    pub(crate) name: String,
    /// Functions and methods, however sure the use is. A method's name says
    /// nothing about its receiver.
    pub(crate) functions: HashSet<String>,
    /// Types built, matched on, or named as a type or in front of `::`.
    pub(crate) types: HashSet<String>,
}

/// What the walk kept for one body; aliases are resolved at its end.
#[derive(Default)]
pub(super) struct BodyRecord {
    /// The names that lead here: the function's, or that of each `static` a
    /// macro declares.
    owners: Vec<String>,
    /// Functions and methods, however sure the use is, in any build.
    functions: HashSet<String>,
    /// What the calls of each say about what it runs.
    kinds: HashMap<String, CallKind>,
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
    column: usize,
    name: String,
}

/// A `macro_rules!` definition. What its body uses is used where the macro is
/// invoked, which is known only after the walk.
pub(super) struct Definition {
    /// `name!`, as an invocation is recorded — see `invocation_of` — and the
    /// same for every alias.
    invoked_as: Vec<String>,
    /// `#[macro_export]`: code outside the workspace may invoke it.
    exported: bool,
    pub(super) sets: Sets,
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
    pub(super) calls: SplitNames,
    pub(super) values: SplitNames,
    pub(super) possible: SplitNames,
    /// What an own macro is handed by name. It may run these, which keeps no
    /// function nothing calls; but one in a ring has a caller (see `call_rings`).
    pub(super) handed: SplitNames,
    pub(super) types: HashSet<String>,
    leads: HashSet<String>,
}

impl Sets {
    /// Operation: six unions, own calls in closures.
    pub(super) fn absorb(&mut self, other: Sets) {
        let absorb = |names: &mut SplitNames, other| names.absorb(other);
        absorb(&mut self.calls, other.calls);
        absorb(&mut self.values, other.values);
        absorb(&mut self.possible, other.possible);
        absorb(&mut self.handed, other.handed);
        self.types.extend(other.types);
        self.leads.extend(other.leads);
    }

    /// Operation: two unions over the sets, own calls in closures.
    fn record(&self, owners: Vec<String>, test: Option<TestSite>) -> BodyRecord {
        let all = |set: fn(&SplitNames) -> &ContextRefs| {
            let sets = [&self.calls, &self.values, &self.possible].into_iter();
            let refs = sets.map(set);
            refs.flat_map(|refs| refs.production.iter().chain(&refs.tests))
                .cloned()
                .collect()
        };
        let mut kinds = ContextKinds::default();
        [&self.calls, &self.values, &self.possible]
            .into_iter()
            .for_each(|names| kinds.absorb(&names.kinds));
        BodyRecord {
            owners,
            functions: all(|names| &names.refs),
            kinds: kinds.both(),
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
    /// Operation: six swaps, no own calls.
    fn swap_sets(&mut self, other: &mut Sets) {
        std::mem::swap(&mut self.names, &mut other.calls);
        std::mem::swap(&mut self.values, &mut other.values);
        std::mem::swap(&mut self.possible, &mut other.possible);
        std::mem::swap(&mut self.handed, &mut other.handed);
        std::mem::swap(&mut self.types, &mut other.types);
        std::mem::swap(&mut self.leads, &mut other.leads);
    }

    /// Walk a function with `inner`, keeping what it uses for itself as well.
    /// Integration: one of two walks.
    pub(super) fn of_one_fn(&mut self, node: &syn::ItemFn, inner: impl FnOnce(&mut Self)) {
        let name = &node.sig.ident;
        // A test written inside a macro may not be one.
        if has_test_attr(&node.attrs) && self.surroundings == Surroundings::Code {
            self.of_one_test(name, inner);
        } else {
            let owners = vec![name.to_string(), free_key(&name.to_string())];
            self.of_function(name, |v| v.of_one_function(owners, inner));
        }
    }

    /// Walk a body, its uses also being those of the code around it: a
    /// `const` or `static` there is evaluated where it is named. What it
    /// belongs to is no function, so a use of either kind leads there.
    /// Operation: the keys, then the walk; own calls in closures.
    pub(super) fn of_one_body(&mut self, owners: Vec<String>, inner: impl FnOnce(&mut Self)) {
        let mut owners = answering_both(owners);
        owners.extend(self.names.in_test.then(|| TEST_CODE.to_string()));
        self.within(inner, |own| own.record(owners, None));
    }

    /// Walk a body that belongs to what `owners` name, the keys of a
    /// function's kind among them (see `call_kinds`).
    /// Operation: the keys, then the walk; own calls in closures.
    pub(super) fn of_one_function(
        &mut self,
        mut owners: Vec<String>,
        inner: impl FnOnce(&mut Self),
    ) {
        owners.extend(self.names.in_test.then(|| TEST_CODE.to_string()));
        let record = |own: &Sets| own.record(owners, None);
        // What a macro writes may run where it stands, a function too.
        match self.surroundings {
            Surroundings::Code => self.on_its_own(inner, record),
            _ => self.within(inner, record),
        }
    }

    /// Walk the test `name` into sets of its own.
    /// Operation: the site, then the walk; own calls in closures.
    fn of_one_test(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        let site = TestSite {
            file: self.file.clone(),
            line: name.span().start().line,
            column: name.span().start().column,
            name: name.to_string(),
        };
        let owners = vec![TEST_CODE.to_string()];
        self.on_its_own(inner, |own| own.record(owners, Some(site)));
    }

    /// Walk a body into sets of its own and record them; they are also those
    /// of the body around it.
    /// Operation: the recorded walk, then a union; own calls in closures.
    fn within(&mut self, inner: impl FnOnce(&mut Self), record: impl FnOnce(&Sets) -> BodyRecord) {
        let own = self.in_own_sets(inner);
        self.bodies.push(record(&own));
        self.absorb_sets(own);
    }

    /// Walk a body into sets of its own and record them, then add them to the
    /// rest once the outermost body ends: not to the body around it, which
    /// does not run what it declares unless it calls it, and a call is an
    /// edge of its own.
    /// Operation: sets swapped around the walk, own calls in closures.
    fn on_its_own(
        &mut self,
        inner: impl FnOnce(&mut Self),
        record: impl FnOnce(&Sets) -> BodyRecord,
    ) {
        let outer = self.nested.replace(Vec::new());
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let own = walk(self);
        self.bodies.push(record(&own));
        let mut done = std::mem::replace(&mut self.nested, outer).unwrap_or_default();
        done.push(own);
        match &mut self.nested {
            Some(nested) => nested.extend(done),
            None => done.into_iter().for_each(|sets| self.absorb_sets(sets)),
        }
    }

    /// What `inner` adds, in fresh sets.
    /// Integration: sets swapped around the walk.
    pub(super) fn in_own_sets(&mut self, inner: impl FnOnce(&mut Self)) -> Sets {
        let mut own = Sets::default();
        own.calls.in_test = self.names.in_test;
        self.swap_sets(&mut own);
        let outermost = std::mem::replace(&mut self.in_body, true);
        inner(self);
        self.in_body = outermost;
        self.swap_sets(&mut own);
        own
    }

    /// Walk the definition of the macro `name` into sets of its own. For the
    /// graph, invoking it leads to what its body uses. Where that does not read
    /// as Rust, it leads to every name there is: one too many only silences.
    /// An item it declares also leads to whatever any invocation is given.
    /// Operation: the recorded walk, own calls in closures.
    pub(super) fn of_one_definition(
        &mut self,
        node: &syn::ItemMacro,
        name: &syn::Ident,
        inner: impl FnOnce(&mut Self),
    ) {
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let sets = walk(self);
        let aliases = self.own_macros.aliases.get(&name.to_string());
        let aliases = aliases.into_iter().flatten().cloned();
        let names: Vec<String> = aliases.chain([name.to_string()]).collect();
        let nodes = |node: fn(&String) -> String| names.iter().map(node).collect::<Vec<_>>();
        let invoked_as = nodes(|name| invocation_of(name));
        let inputs = nodes(|name| input_of(name));
        let unread = || macro_tokens::all_idents(&definition_pieces(&node.mac.tokens).1);
        let record = |sets: &Sets| {
            let mut body = sets.record(invoked_as.clone(), None);
            body.leads.extend(unread());
            body
        };
        self.bodies.push(record(&sets));
        self.bodies.push(BodyRecord {
            owners: answering_both(declared_names(&node.mac.tokens)),
            leads: inputs.into_iter().chain([invocation_of(name)]).collect(),
            ..Default::default()
        });
        // Whoever invokes the macro that writes this one may invoke this one.
        if self.surroundings == Surroundings::MacroSyntax {
            self.leads.insert(invocation_of(name));
        }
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
            let runs = |d: &Definition| {
                d.exported || d.invoked_as.iter().any(|name| invoked.contains(name))
            };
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

    /// Add to the current sets.
    /// Integration: sets swapped around the union.
    pub(super) fn absorb_sets(&mut self, sets: Sets) {
        let mut current = Sets::default();
        self.swap_sets(&mut current);
        current.absorb(sets);
        self.swap_sets(&mut current);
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
    pub(super) fn by_body(&mut self) -> (CallGraph, Vec<TestUses>) {
        let implied = self.calls.uses.implications(&self.declared.enums);
        let mut behind: HashMap<String, Vec<String>> = HashMap::new();
        for (name, implied) in implied.production.into_iter().chain(implied.tests) {
            behind.entry(name).or_default().push(implied);
        }
        let node_of = |name: &String| type_node(name);
        // What stands for a metavariable is nothing's name: one macro's `fn $n`
        // is not the `$f` another one calls.
        let is_real = |name: &String| !name.contains(SUBSTITUTE);
        let mut graph = CallGraph::new();
        let mut tests = Vec::new();
        let renames: Vec<(String, String)> = behind
            .iter()
            .flat_map(|(name, implied)| implied.iter().map(move |i| (name.clone(), i.clone())))
            .collect();
        let renames: Vec<&(String, String)> = renames.iter().collect();
        for (at, mut body) in std::mem::take(&mut self.bodies).into_iter().enumerate() {
            let named = body.heads.iter().chain(&body.types);
            let mut open: Vec<&String> = named.chain(&body.leads).collect();
            let mut reached = HashSet::new();
            while let Some(name) = open.pop() {
                let next = behind.get(name).into_iter().flatten();
                open.extend(next.filter(|name| reached.insert(*name)));
            }
            // Called as an alias, the original is called the same way.
            carry(&mut body.kinds, &renames);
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
            for owner in body.owners.into_iter().filter(is_real) {
                graph.entry(owner).or_default().push(node.clone());
            }
            let keyed = functions.iter().map(|name| key(name, &body.kinds));
            let uses = keyed.chain(leads);
            graph.insert(node, uses.filter(is_real).collect());
            tests.extend(body.test.map(|site| TestUses {
                file: site.file,
                line: site.line,
                column: site.column,
                name: site.name,
                functions,
                types: body.types,
            }));
        }
        (graph, tests)
    }
}
