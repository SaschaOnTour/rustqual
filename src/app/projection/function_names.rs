//! The name a finding shows for its function: the one the analysis gives the
//! function whose name stands where the finding says. Each check spells a
//! name its own way (`Foo::alpha`, a bare `q`); the place says which function
//! it is, and its findings then all name it alike.

use std::collections::HashMap;

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::domain::FunctionPlace;

/// The analysed functions by the place of their name.
pub(crate) struct FunctionNames {
    /// `None` where functions of different names stand at one place: a
    /// macro wrote them, and the place does not say which one is meant.
    by_place: HashMap<FunctionPlace, Option<String>>,
}

impl FunctionNames {
    /// Operation: one map over the analysed functions.
    pub(crate) fn new(results: &[FunctionAnalysis]) -> Self {
        let mut by_place: HashMap<FunctionPlace, Option<String>> = HashMap::new();
        results.iter().for_each(|f| {
            let name = Some(f.qualified_name.clone());
            by_place
                .entry(f.place())
                .and_modify(|known| {
                    if *known != name {
                        *known = None;
                    }
                })
                .or_insert(name);
        });
        Self { by_place }
    }

    /// The analysis's name for the function at `place`; `own`, the check's
    /// own spelling, where no analysed function stands there or the place
    /// does not say which.
    /// Integration: the lookup, else the own spelling.
    pub(crate) fn of(&self, place: &FunctionPlace, own: &str) -> String {
        self.find(place).unwrap_or_else(|| own.to_string())
    }

    /// The analysis's name for the function at `place`, if one stands there
    /// and the place says which.
    /// Operation: one lookup.
    pub(crate) fn find(&self, place: &FunctionPlace) -> Option<String> {
        self.by_place.get(place).cloned().flatten()
    }
}
