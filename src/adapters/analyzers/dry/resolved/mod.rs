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
mod paths;
mod places;
mod scopes;
mod standing;
mod uses;

use std::collections::{HashMap, HashSet};

use uses::Uses;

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

/// The file of a declaration, its line and its name.
pub(crate) type Declaration<'a> = (&'a str, usize, &'a str);

#[derive(Default)]
pub(crate) struct Resolved {
    /// By file, line and name.
    verdicts: HashMap<String, HashMap<(usize, String), Verdict>>,
    /// The files the index was made from in another state.
    pub(crate) outdated: Vec<String>,
    /// The indexes made from other code.
    pub(crate) foreign: Vec<String>,
    /// The number of files it was made from as they are.
    pub(crate) fitting: usize,
}

impl Resolved {
    /// Operation: who uses what, then which names that leaves open, own calls in
    /// closures.
    pub(crate) fn of(
        index: &ScipIndex,
        parsed: &[(String, String, syn::File)],
        cfg_test_files: &HashSet<String>,
        declared: &[Declaration<'_>],
    ) -> Self {
        let uses = || Uses::of(index, parsed, cfg_test_files);
        let verdicts = |uses: &Uses<'_>| uses.verdicts(parsed, declared);
        if !index.outdated.is_empty() || !index.foreign.is_empty() {
            return Self {
                outdated: index.outdated.clone(),
                foreign: index.foreign.clone(),
                ..Self::default()
            };
        }
        let uses = uses();
        let verdicts = match uses.outdated.is_empty() {
            true => verdicts(&uses),
            false => HashMap::new(),
        };
        Self {
            verdicts,
            outdated: uses.outdated,
            foreign: Vec::new(),
            fitting: uses.fitting,
        }
    }

    /// Operation: lookup, no own calls.
    pub(crate) fn verdict(&self, (file, line, name): Declaration<'_>) -> Verdict {
        let verdicts = self.verdicts.get(file);
        let verdict = verdicts.and_then(|file| file.get(&(line, name.to_string())));
        *verdict.unwrap_or(&Verdict::Unclear)
    }
}
