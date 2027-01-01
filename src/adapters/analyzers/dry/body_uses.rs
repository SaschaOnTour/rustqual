//! What each body of code uses — a function's, a test's, a `static`'s: the
//! same walk that answers for the whole workspace, kept apart per body. From
//! that come TQ-002's answer for each test and the call graph TQ-003 follows.

use super::call_kinds::{answering_both, free_key, CallKind, ContextKinds};
use std::collections::{HashMap, HashSet};

use super::call_targets::CallTargetCollector;
use super::macro_input::Surroundings;
use super::split_names::{ContextRefs, SplitCollector, SplitNames};
use crate::adapters::shared::cfg_test::has_test_attr;
use crate::adapters::shared::declared_function::scoped_key;

/// What using a name leads to: what the body of that function uses, or the
/// initialiser of that `static`. Keyed by bare name, like every other set; a
/// type by its `type_node`, all test code by `TEST_CODE`. Each name leads to a
/// node of the body, which holds the uses: an item macro may declare thousands
/// of names, each using everything the macro is given.
pub(crate) type CallGraph = HashMap<String, Vec<String>>;

/// The node that leads to what code only tests have uses.
pub(crate) const TEST_CODE: &str = "test code";

/// The node that leads to what the function of test code declared at `at` in
/// `file` uses, where it is no test: TQ-003 starts there unless DRY-002
/// reports the function dead, since no test runs a function nothing calls.
/// Trivial: one format.
pub(crate) fn test_function_node(file: &str, (line, column): (usize, usize)) -> String {
    format!("{TEST_FUNCTION}{file}:{line}:{column}")
}

/// How the node of every body begins.
pub(crate) const BODY: &str = "body ";

/// How every `test_function_node` begins.
pub(crate) const TEST_FUNCTION: &str = "test function ";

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
    pub(super) owners: Vec<String>,
    /// Functions and methods, however sure the use is, in any build.
    pub(super) functions: HashSet<String>,
    /// What the calls of each say about what it runs.
    pub(super) kinds: HashMap<String, CallKind>,
    pub(super) heads: HashSet<String>,
    pub(super) types: HashSet<String>,
    /// Read for the graph alone.
    pub(super) leads: HashSet<String>,
    /// For a test: where it is.
    pub(super) test: Option<TestSite>,
}

impl BodyRecord {
    /// A body that uses nothing itself and leads to `leads`.
    /// Trivial: struct construction.
    pub(super) fn leading(owners: Vec<String>, leads: HashSet<String>) -> Self {
        Self {
            owners,
            leads,
            ..Self::default()
        }
    }
}

pub(super) struct TestSite {
    pub(super) file: String,
    pub(super) line: usize,
    pub(super) column: usize,
    pub(super) name: String,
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
    pub(super) fn record(&self, owners: Vec<String>, test: Option<TestSite>) -> BodyRecord {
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
        self.in_helper = self.helper_files.contains(path);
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
            // A call names `r#match` as `match`: so does its body's owner.
            let plain = syn::ext::IdentExt::unraw(name).to_string();
            let mut owners = vec![plain.clone(), free_key(&plain)];
            // A function a block declares is also reached by its own key.
            let start = name.span().start();
            let at = self.locals.function_at(&plain, self.names.in_test);
            if at == Some((start.line, start.column)) {
                let key = scoped_key(&plain, &self.file, (start.line, start.column));
                owners.extend([free_key(&key), key]);
            }
            let at = (start.line, start.column);
            self.of_function(name, |v| v.of_one_function(owners, at, inner));
        }
    }

    /// Walk a body, its uses also being those of the code around it: a
    /// `const` or `static` there is evaluated where it is named. What it
    /// belongs to is no function, so a use of either kind leads there.
    /// Operation: the keys, then the walk; own calls in closures.
    pub(super) fn of_one_body(&mut self, owners: Vec<String>, inner: impl FnOnce(&mut Self)) {
        let mut owners = answering_both(owners);
        let test_code = self.names.in_test && !self.in_helper;
        owners.extend(test_code.then(|| TEST_CODE.to_string()));
        let record = |own: &Sets| own.record(owners, None);
        // One a helper file declares outside a body is a helper's body: a
        // test reaches it only by naming it, an edge of the graph.
        let helpers = self.in_helper && !self.in_body && self.surroundings == Surroundings::Code;
        match helpers {
            true => self.of_a_helper(inner, record),
            false => self.within(inner, record),
        }
    }

    /// Walk the initialiser of a `const` or `static`, reached by its name:
    /// outside a body of test code or a helper file it is a node of its own,
    /// no test's start (`of_a_helper`); in a body other than a test's own it
    /// is one too, not part of the body around it, which does not evaluate
    /// it unless it names it. In a test's own body it stays part of the test:
    /// TQ-002 reads what the test itself uses. Elsewhere as `of_one_body`.
    /// Operation: the case, then the walk; own calls in closures.
    pub(super) fn of_one_value(&mut self, owners: Vec<String>, inner: impl FnOnce(&mut Self)) {
        let code = self.surroundings == Surroundings::Code;
        let record = |own: &Sets| own.record(answering_both(owners), None);
        match (
            self.reached_by_name(),
            self.in_body && !self.in_a_test && code,
        ) {
            (true, _) => self.of_a_helper(inner, record),
            (false, true) => self.on_its_own(inner, record, false),
            (false, false) => self.within(inner, record),
        }
    }

    /// Whether an item outside any body of test code or a helper file is
    /// reached by its name alone: no test uses it by being compiled.
    /// Operation: flags.
    pub(super) fn reached_by_name(&self) -> bool {
        let code = self.surroundings == Surroundings::Code;
        (self.names.in_test || self.in_helper) && !self.in_body && code
    }

    /// Walk a body of a helper file, or an item reached by its name alone,
    /// into sets of its own and record them; they are a use, roots of the
    /// ring graph, but no test's own (`inside_tests`).
    /// Operation: the recorded walk, then a union; own calls in closures.
    pub(super) fn of_a_helper(
        &mut self,
        inner: impl FnOnce(&mut Self),
        record: impl FnOnce(&Sets) -> BodyRecord,
    ) {
        let own = self.in_own_sets(inner);
        self.bodies.push(record(&own));
        self.root(&own);
        self.inside_tests.absorb(own);
    }

    /// Walk a body that belongs to what `owners` name, the keys of a
    /// function's kind among them (see `call_kinds`).
    /// Operation: the keys, then the walk; own calls in closures.
    pub(super) fn of_one_function(
        &mut self,
        mut owners: Vec<String>,
        at: (usize, usize),
        inner: impl FnOnce(&mut Self),
    ) {
        // A function declared in a body is reached through a call alone; one
        // of test code also from its own node, a start unless it is dead.
        let test_code = self.names.in_test && !self.in_body && !self.in_helper;
        owners.extend(test_code.then(|| test_function_node(&self.file, at)));
        let record = |own: &Sets| own.record(owners, None);
        // Its body is no test's own, not even in a test's body.
        let inner = |v: &mut Self| {
            let outer = std::mem::replace(&mut v.in_a_test, false);
            inner(v);
            v.in_a_test = outer;
        };
        // What a macro writes may run where it stands, a function too.
        match (self.surroundings, test_code) {
            (Surroundings::Code, false) => self.on_its_own(inner, record, false),
            (Surroundings::Code, true) => self.on_its_own(inner, record, true),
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
        let inner = |v: &mut Self| {
            let outer = std::mem::replace(&mut v.in_a_test, true);
            inner(v);
            v.in_a_test = outer;
        };
        self.on_its_own(inner, |own| own.record(owners, Some(site)), false);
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
    /// edge of its own. What a function declared in a body of test code uses
    /// is kept apart (`inside_tests`): a test reaches it only by calling it;
    /// with `apart`, so is what the function itself uses (`test_functions`).
    /// Operation: sets swapped around the walk, own calls in closures.
    fn on_its_own(
        &mut self,
        inner: impl FnOnce(&mut Self),
        record: impl FnOnce(&Sets) -> BodyRecord,
        apart: bool,
    ) {
        let outer = self.nested.replace(Vec::new());
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let own = walk(self);
        self.bodies.push(record(&own));
        let mut done = std::mem::replace(&mut self.nested, outer).unwrap_or_default();
        done.push(own);
        match &mut self.nested {
            Some(nested) => nested.extend(done),
            None => {
                let outermost = done.pop();
                // In a helper file such a function is part of the helper
                // around it; in a test what it uses is a root of the ring
                // graph, as the test's own uses are.
                let in_helper = self.in_helper;
                done.into_iter()
                    .for_each(|sets| match sets.calls.in_test && !in_helper {
                        true => {
                            self.root(&sets);
                            self.inside_tests.absorb(sets)
                        }
                        false => self.absorb_sets(sets),
                    });
                // A function of test code that is no test keeps its own
                // apart: no test's own use (see `test_function_node`).
                // It is a root of the ring graph, as a test is.
                outermost.into_iter().for_each(|sets| match apart {
                    true => {
                        self.root(&sets);
                        self.test_functions.absorb(sets)
                    }
                    false => self.absorb_sets(sets),
                });
            }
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
    /// Operation: segment selection, own call for the renames.
    pub(super) fn mention_type(&mut self, path: &syn::Path, itself: bool) {
        let spelled = self.surroundings == Surroundings::Spelled;
        if !spelled && !self.declared.leads_to_std(path) {
            // `P { .. }` after `use crate::Pair as P;` in the block builds a `Pair`.
            for path in self.through_block_renames(path, false).all() {
                let skipped = usize::from(!itself);
                let named = path.segments.iter().rev().skip(skipped);
                let named = named.take(2 - skipped);
                self.types
                    .extend(named.map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string()));
            }
        }
    }
}
