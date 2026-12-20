//! Who uses which symbol of an index, and for which names that is all there is
//! to know.

mod verdicts;

use std::collections::{HashMap, HashSet};

use super::contexts::{FileContexts, Place};
use super::forms::Form;
use super::places::{named_places, Named};
use super::symbols::{is_field, owner_of, package_of, parent_of};
use super::value_types::type_names;
use super::Declaration;
use crate::adapters::analyzers::dry::field_uses::{FieldAt, FieldUses};
use crate::adapters::analyzers::dry::macro_reach::collect_macro_bodies;
use crate::adapters::source::scip::{Occurrence, ScipIndex, SymbolId};

/// What the index says, read against the code.
pub(super) struct Uses<'a> {
    index: &'a ScipIndex,
    production: HashSet<SymbolId>,
    tests: HashSet<SymbolId>,
    /// What stands declared, by file, line and name. `None` if two things do.
    declared: HashMap<Declaration<'a>, Option<SymbolId>>,
    /// Everything with a declaration in the index.
    known: HashSet<SymbolId>,
    /// What is declared for tests only.
    of_tests: HashSet<SymbolId>,
    /// What is around each name, by file.
    contexts: HashMap<&'a str, FileContexts>,
    /// What code does with its fields, and what it compares.
    fields: &'a FieldUses,
    /// The names in the types of what production compares.
    compared: HashSet<String>,
    /// The packages of `known`.
    packages: HashSet<&'a str>,
    /// Functions an attribute macro gets to see, by file and line.
    handed_to_macros: HashSet<(&'a str, usize)>,
    named_by_attributes: HashSet<(String, Form)>,
    own_macros: HashSet<String>,
    pub(super) outdated: Vec<String>,
    pub(super) fitting: usize,
}

impl<'a> Uses<'a> {
    /// Operation: one pass over the files, own calls in closures.
    pub(super) fn of(
        index: &'a ScipIndex,
        (parsed, cfg_test_files): (&'a [(String, String, syn::File)], &HashSet<String>),
        fields: &'a FieldUses,
    ) -> Self {
        let mut uses = Self {
            index,
            production: HashSet::new(),
            tests: HashSet::new(),
            declared: HashMap::new(),
            known: HashSet::new(),
            of_tests: HashSet::new(),
            contexts: HashMap::new(),
            fields,
            compared: HashSet::new(),
            packages: HashSet::new(),
            handed_to_macros: HashSet::new(),
            named_by_attributes: HashSet::new(),
            own_macros: HashSet::new(),
            outdated: Vec::new(),
            fitting: 0,
        };
        let own_macros = || collect_macro_bodies(parsed).into_keys().collect();
        let own_macros: HashSet<String> = own_macros();
        let contexts = |path: &String, file| {
            FileContexts::of(file, cfg_test_files.contains(path), &own_macros)
        };
        uses.own_macros = own_macros.clone();
        let mut not_read: HashMap<&str, &[Occurrence]> = index.files().collect();
        for (path, source, file) in parsed {
            let Some(occurrences) = index.places(path) else {
                continue;
            };
            let contexts = || contexts(path, file);
            let mut add = |names: &[Named<'a>], contexts: &_| uses.add_file(path, names, contexts);
            match named_places(source, (index, occurrences)) {
                Some(names) => {
                    let contexts = contexts();
                    add(&names, &contexts);
                    uses.contexts.insert(path, contexts);
                    not_read.remove(path.as_str());
                    uses.fitting += 1;
                }
                None => uses.outdated.push(path.clone()),
            }
        }
        let unread = not_read.into_values().flatten().copied();
        uses.add_unread(unread);
        uses
    }

    /// Operation: one pass over the names, own calls in closures.
    fn add_file(&mut self, path: &'a str, names: &[Named<'a>], contexts: &FileContexts) {
        let symbols = names.iter().filter_map(|n| Some((n.place, n.symbol?)));
        let symbols: HashMap<Place, SymbolId> = symbols.collect();
        let around = |place| -> HashSet<SymbolId> {
            let owners = contexts.owners_of(place);
            owners.filter_map(|o| symbols.get(&o).copied()).collect()
        };
        let in_use = |place| contexts.in_use(place);
        let in_test = |place| contexts.in_test(place);
        let mut declare = |id, at| self.declare(id, at);
        let defined = names.iter().filter(|n| n.defines);
        for name in defined {
            if let Some(id) = name.symbol {
                declare(id, (path, name.place.0, name.text));
            }
        }
        let of_tests = names.iter().filter(|n| n.defines && in_test(n.place));
        self.of_tests.extend(of_tests.filter_map(|n| n.symbol));
        let used = names.iter().filter(|n| !n.defines && !in_use(n.place));
        let is_filled = |place: &Place| self.is_field_at(path, place, FieldAt::Filled);
        // Filling a field is no use of it, but one of its type.
        let used_by = |id, place: &Place| match is_filled(place) && self.is_field(id) {
            true => self.parent(id),
            false => Some(id),
        };
        let used = used.filter_map(|n| Some((used_by(n.symbol?, &n.place)?, n.place)));
        let used: Vec<(SymbolId, Place)> = used.collect();
        for (id, place) in used {
            self.add_use(id, &around(place), in_test(place));
        }
        let compared = self.fields.compared.get(path).into_iter().flatten();
        let compared = compared.filter(|value| !in_test(value.place));
        let symbol = |n: &Named<'a>| n.symbol.map(|id| self.index.symbol(id));
        let known = || {
            let known = names.iter().map(|n| (n.place, (symbol(n), n.printed)));
            type_names(compared, &known.collect())
        };
        let compared = known();
        self.compared.extend(compared);
        let handed = contexts.handed_to_macros.iter().map(|at| (path, at.0));
        self.handed_to_macros.extend(handed);
        let named = contexts.named_by_attributes.iter().cloned();
        self.named_by_attributes.extend(named);
    }

    /// A file that is not analysed, or is another one by now, may use what it
    /// names.
    /// Operation: one pass over the places, own calls in closures.
    fn add_unread(&mut self, occurrences: impl Iterator<Item = Occurrence>) {
        let add = |this: &mut Self, id| this.add_use(id, &HashSet::new(), false);
        for occurrence in occurrences {
            match (occurrence.symbol, occurrence.defines) {
                (Some(id), false) => add(self, id),
                (Some(id), true) => self.known.extend([id]),
                (None, _) => {}
            }
        }
    }

    /// Operation: three inserts, own call in the closure.
    fn declare(&mut self, id: SymbolId, at: Declaration<'a>) {
        let package = |id| package_of(self.index.symbol(id));
        self.packages.extend(package(id));
        self.known.insert(id);
        let declared = self.declared.entry(at).or_insert(Some(id));
        if *declared != Some(id) {
            *declared = None;
        }
    }

    /// A use of something by itself is none. One of a variant is one of its
    /// enum, which an import of the variant leaves unnamed.
    /// Operation: filter + insert, own call in the closure.
    fn add_use(&mut self, id: SymbolId, around: &HashSet<SymbolId>, in_test: bool) {
        let parent = || self.parent(id);
        let used = [Some(id), parent()].into_iter().flatten();
        let used: Vec<SymbolId> = used.filter(|id| !around.contains(id)).collect();
        match in_test {
            true => self.tests.extend(used),
            false => self.production.extend(used),
        }
    }

    /// Operation: lookup, no own calls.
    fn is_field_at(&self, path: &str, place: &Place, what: FieldAt) -> bool {
        let fields = self.fields.places.get(path);
        fields.and_then(|fields| fields.get(place)) == Some(&what)
    }

    /// What it is a member of.
    /// Trivial: lookup.
    fn parent(&self, id: SymbolId) -> Option<SymbolId> {
        self.index.find(parent_of(self.index.symbol(id))?)
    }

    /// Trivial: delegation.
    fn is_field(&self, id: SymbolId) -> bool {
        is_field(self.index.symbol(id))
    }

    /// The types production compares as a whole, by what `#[derive(PartialEq)]`
    /// puts in place.
    /// So do the values whose types are printed.
    /// Operation: filter, own call in the closure.
    pub(super) fn compared(&self) -> HashSet<String> {
        let owner = |symbol: &str| owner_of(symbol).map(str::to_string);
        let symbols = self.production.iter().map(|id| self.index.symbol(*id));
        let of_comparison = symbols.filter(|s| s.contains("PartialEq<") && s.ends_with("]eq()."));
        let named = of_comparison.filter_map(owner);
        named.chain(self.compared.iter().cloned()).collect()
    }
}
