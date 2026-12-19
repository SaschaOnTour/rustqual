//! Consuming what a `use` bound consumes what is behind it: the names a set of
//! heads implies, brought into the set.

use std::collections::{HashMap, HashSet};

use super::split_names::ContextRefs;
use super::use_bindings::Implications;

impl ContextRefs {
    /// Bring every name the *heads* imply into each set, each with the
    /// implications its context can see. Only a head — a name used
    /// unqualified — can consume what a `use` bound: `Kind::Circle` resolves
    /// through `Kind` and says nothing about the `Circle` a `use Shape::*`
    /// brought in, and `m::perform()` is not the `perform` a rename bound.
    /// Resolving against every mention instead kept a glob-imported enum alive
    /// whenever any other enum's same-named variant was used anywhere.
    ///
    /// A `use` that only exists inside a `#[cfg(test)]` module can only ever
    /// serve tests, however a production name may happen to coincide with the
    /// alias — resolving such a rename against the production set reported a
    /// working `qual:test_helper` as spent. The other direction is open on
    /// purpose: a production `use` is visible to a test module that says
    /// `use super::*`, so the test set is widened by both lists.
    /// Over-approximating there can only turn `uncalled` into `testonly`,
    /// never invent a finding.
    /// Operation: two delegations.
    pub(crate) fn widen_by_implications(&mut self, heads: &ContextRefs, implied: &ByAlias<'_>) {
        widen_from(&mut self.production, &heads.production, &implied.production);
        widen_from(&mut self.tests, &heads.tests, &implied.tests);
    }
}

/// What each name implies, for each context: tests see both lists.
pub(crate) struct ByAlias<'a> {
    production: HashMap<&'a str, Vec<&'a str>>,
    tests: HashMap<&'a str, Vec<&'a str>>,
}

impl Implications {
    /// Operation: grouping by name, no own calls.
    pub(crate) fn by_alias(&self) -> ByAlias<'_> {
        let mut by_alias = ByAlias {
            production: HashMap::new(),
            tests: HashMap::new(),
        };
        let pairs = self.production.iter().map(|pair| (pair, false));
        for ((name, implied), in_test) in pairs.chain(self.tests.iter().map(|pair| (pair, true))) {
            if !in_test {
                by_alias.production.entry(name).or_default().push(implied);
            }
            by_alias.tests.entry(name).or_default().push(implied);
        }
        by_alias
    }
}

/// Bring into `set` every name the `heads` imply.
///
/// A `use X as Y` is exposure like any other `use` — it keeps nothing alive by
/// itself. But once something *calls* `Y`, the call site can only ever say `Y`,
/// and the declaration is named `X`. This is the one shape where consumption
/// and the declaration's name cannot meet without the `use` in between (a
/// variant import is the other: `Circle` is said, `Shape` is meant), so the
/// pairs are applied afterwards to each set on its own (see
/// `ContextRefs::widen_by_implications` for the contexts), starting from the
/// heads alone, and a `use` nobody consumes still brings nothing back.
/// Operation: worklist along the aliases, no own calls.
fn widen_from(
    set: &mut HashSet<String>,
    heads: &HashSet<String>,
    implied: &HashMap<&str, Vec<&str>>,
) {
    let mut open: Vec<&str> = heads.iter().map(String::as_str).collect();
    let mut reached: HashSet<&str> = open.iter().copied().collect();
    while let Some(name) = open.pop() {
        let next = implied.get(name).into_iter().flatten();
        open.extend(next.filter(|name| reached.insert(name)));
    }
    set.extend(reached.into_iter().map(str::to_string));
}
