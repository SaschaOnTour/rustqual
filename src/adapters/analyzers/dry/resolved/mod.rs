//! What an index of resolved names says about each declaration: whether
//! anything uses it, where its name alone cannot tell it from its namesakes.
//!
//! An index has gaps. It knows nothing about the body of a `macro_rules!`, the
//! placeholders of a string, or code behind a `cfg` it was not made for. And it
//! has one meaning for each place, that in one build, in one crate, of one
//! expansion. A name at such a place leaves open what it can mean by the way it
//! is written there (`forms`), and the answer for that is `Unclear`. What merely
//! shares the name is not spared: a dead item missed is worse than one reported
//! that is in use. If the code has changed since, the answer is `Unclear` for all.

mod aliases;
mod contexts;
mod forms;
mod macro_names;
mod meaning;
mod open_places;
mod paths;
mod places;
mod scopes;
mod standing;
mod symbols;
mod uses;
mod value_types;

use std::collections::{HashMap, HashSet};

pub(crate) use contexts::{place_of, Place};
use uses::Uses;

use super::field_uses::FieldUses;
use super::split_names::ContextRefs;
use crate::adapters::shared::cfg_test_files::unmounted_test_files;
use crate::adapters::shared::crate_roots::CrateRoots;
use crate::adapters::shared::workspace::Workspace;
use crate::adapters::source::scip::ScipIndex;

/// Who uses a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Production,
    Tests,
    Nobody,
    /// The index does not settle it.
    Unclear,
}

impl Verdict {
    /// The verdict as a declaration of a helper file (`[tests] helper_paths`)
    /// reads it: its uses are test uses, as code for the tests, so "tests"
    /// says there what "production" says elsewhere: in use, unless it is a
    /// ring of its own.
    /// Operation: one match.
    pub(crate) fn in_helper_file(self, helper: bool) -> Self {
        match (self, helper) {
            (Verdict::Tests, true) => Verdict::Production,
            (verdict, _) => verdict,
        }
    }

    /// Whether nothing but `by` uses it. Where the index does not say so, the
    /// names do: what only a dead type uses is found by them.
    /// Operation: one match, no own calls.
    pub(crate) fn only(self, by: Verdict, names_say_so: bool) -> bool {
        match self {
            Verdict::Tests | Verdict::Nobody => self == by,
            Verdict::Production | Verdict::Unclear => names_say_so,
        }
    }
}

/// The file of a declaration, where its name stands (line, and column in
/// characters) and the name: two declarations of one name may share a line.
pub(crate) type Declaration<'a> = (&'a str, Place, &'a str);

/// A declaration by owned file, place and name.
type DeclaredAt = (String, Place, String);

#[derive(Default)]
pub(crate) struct Resolved {
    /// By file, place and name.
    verdicts: HashMap<String, HashMap<(Place, String), Verdict>>,
    /// What a document the analysis does not read uses, by file, place and
    /// name.
    used_unseen: HashSet<DeclaredAt>,
    /// The types that are compared with a derived `PartialEq`.
    compared: ContextRefs,
    /// The files the index was made from in another state.
    pub(crate) outdated: Vec<String>,
    /// The indexes made from other code.
    pub(crate) foreign: Vec<String>,
    /// Why the index is not used where the file at its stamp's place cannot
    /// vouch for it.
    pub(crate) refused: Vec<String>,
    /// The number of files it was made from as they are.
    pub(crate) fitting: usize,
    /// The crate roots among the analysed files that no index knows: what
    /// their crates use is judged by names.
    pub(crate) unindexed_roots: Vec<String>,
}

/// The crate roots among `parsed` that `index` has no document of, sorted;
/// not those in a `tests/` folder that no test target mounts (a fixture
/// project), which are not judged.
/// Operation: filter over the paths, own calls in closures.
fn unindexed_roots(
    index: &ScipIndex,
    parsed: &[(String, String, syn::File)],
    roots: &CrateRoots,
) -> Vec<String> {
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    let fixtures = unmounted_test_files(&refs, roots);
    let is_root = |path: &&String| roots.is_root(path) && !fixtures.contains(*path);
    let unknown = |path: &&String| index.places(path).is_none();
    let roots = parsed.iter().map(|(path, _, _)| path).filter(is_root);
    let mut found: Vec<String> = roots.filter(unknown).cloned().collect();
    found.sort();
    found
}

impl Resolved {
    /// Operation: who uses what, then which names that leaves open, own calls in
    /// closures.
    pub(crate) fn of(
        index: &ScipIndex,
        (parsed, cfg_test_files): (&[(String, String, syn::File)], &HashSet<String>),
        fields: &FieldUses,
        declared: &[Declaration<'_>],
        workspace: &Workspace,
    ) -> Self {
        let uses = || Uses::of(index, (parsed, cfg_test_files), fields);
        let compared = |uses: &Uses<'_>| uses.compared();
        let verdicts = |uses: &Uses<'_>| uses.verdicts(parsed, declared, workspace);
        let not_used = [&index.outdated, &index.foreign, &index.refused];
        if not_used.iter().any(|reasons| !reasons.is_empty()) {
            return Self {
                outdated: index.outdated.clone(),
                foreign: index.foreign.clone(),
                refused: index.refused.clone(),
                ..Self::default()
            };
        }
        let uses = uses();
        let verdicts = match uses.outdated.is_empty() {
            true => verdicts(&uses),
            false => HashMap::new(),
        };
        // Where an analysed file no longer fits, its old uses read as unseen.
        let used_unseen = match uses.outdated.is_empty() {
            true => uses.used_unseen(declared),
            false => HashSet::new(),
        };
        Self {
            verdicts,
            used_unseen,
            compared: compared(&uses),
            outdated: uses.outdated,
            foreign: Vec::new(),
            refused: Vec::new(),
            fitting: uses.fitting,
            unindexed_roots: unindexed_roots(index, parsed, &workspace.roots),
        }
    }

    /// The types that are compared, and those they contain, where `contents` are
    /// the names in the fields of each.
    /// Operation: walk from the compared types inwards, no own calls.
    pub(crate) fn compared_with(&self, contents: &HashMap<String, HashSet<String>>) -> ContextRefs {
        let with_contents = |compared: &HashSet<String>| {
            let mut open: Vec<&String> = compared.iter().collect();
            let mut seen = HashSet::new();
            while let Some(name) = open.pop() {
                if seen.insert(name.clone()) {
                    open.extend(contents.get(name).into_iter().flatten());
                }
            }
            seen
        };
        ContextRefs {
            production: with_contents(&self.compared.production),
            tests: with_contents(&self.compared.tests),
        }
    }

    /// Whether a document the index lists and the analysis does not read
    /// uses the item declared there: an `include!`d file, another member's
    /// code. Such a use is no edge of the call graph.
    /// Operation: lookup.
    pub(crate) fn used_unseen(&self, (file, place, name): Declaration<'_>) -> bool {
        let key = (file.to_string(), place, name.to_string());
        self.used_unseen.contains(&key)
    }

    /// Operation: lookup, no own calls.
    pub(crate) fn verdict(&self, (file, place, name): Declaration<'_>) -> Verdict {
        let verdicts = self.verdicts.get(file);
        let verdict = verdicts.and_then(|file| file.get(&(place, name.to_string())));
        *verdict.unwrap_or(&Verdict::Unclear)
    }
}
