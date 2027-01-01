//! Who uses which symbol of an index, and for which names that is all there is
//! to know.

mod verdicts;

use std::collections::{HashMap, HashSet};

use super::contexts::{FileContexts, Place};
use super::forms::Form;
use super::places::{named_places, plain, Named};
use super::symbols::{is_field, owner_of, package_of, parent_of};
use super::value_types::{type_names, Known};
use super::{Declaration, DeclaredAt};
use crate::adapters::analyzers::dry::field_uses::{FieldAt, FieldUses};
use crate::adapters::analyzers::dry::macro_reach::collect_macro_bodies;
use crate::adapters::analyzers::dry::split_names::ContextRefs;
use crate::adapters::source::scip::{Occurrence, ScipIndex, SymbolId};

/// What the index says, read against the code.
pub(super) struct Uses<'a> {
    index: &'a ScipIndex,
    production: HashSet<SymbolId>,
    tests: HashSet<SymbolId>,
    /// What a document the analysis does not read uses (an `include!`d
    /// file, another member's code).
    unseen: HashSet<SymbolId>,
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
    /// The names in the types of what is compared.
    compared: ContextRefs,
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
            unseen: HashSet::new(),
            declared: HashMap::new(),
            known: HashSet::new(),
            of_tests: HashSet::new(),
            contexts: HashMap::new(),
            fields,
            compared: ContextRefs::default(),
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
                declare(id, (path, name.place, name.text));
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
        self.add_compared(path, names, contexts);
        let handed = contexts.handed_to_macros.iter().map(|at| (path, at.0));
        self.handed_to_macros.extend(handed);
        let named = contexts.named_by_attributes.iter().cloned();
        self.named_by_attributes.extend(named);
    }

    /// The types of what the file compares.
    /// Operation: two passes over the values, own calls in closures.
    fn add_compared(&mut self, path: &str, names: &[Named<'a>], contexts: &FileContexts) {
        let Some(compared) = self.fields.compared.get(path) else {
            return;
        };
        let mut known: HashMap<Place, Vec<Known<'_>>> = HashMap::new();
        for name in names {
            let symbol = name.symbol.map(|id| self.index.symbol(id));
            let printed = name.printed.iter().map(|text| (symbol, Some(*text)));
            let unknown = name.printed.is_empty().then_some((symbol, None));
            let meanings = known.entry(name.place).or_default();
            meanings.extend(printed.chain(unknown));
        }
        let types = |in_test| {
            let values = compared.iter();
            let values = values.filter(|value| contexts.in_test(value.place) == in_test);
            type_names(values, &known)
        };
        self.compared.production.extend(types(false));
        self.compared.tests.extend(types(true));
    }

    /// A file that is not analysed, or is another one by now, may use what it
    /// names.
    /// Operation: one pass over the places, own calls in closures.
    fn add_unread(&mut self, occurrences: impl Iterator<Item = Occurrence>) {
        let add = |this: &mut Self, id| {
            this.unseen.insert(id);
            this.add_use(id, &HashSet::new(), false)
        };
        for occurrence in occurrences {
            match (occurrence.symbol, occurrence.defines) {
                (Some(id), false) => add(self, id),
                (Some(id), true) => self.known.extend([id]),
                (None, _) => {}
            }
        }
    }

    /// Those of `declared` a document the analysis does not read uses.
    /// Operation: filter, own call in the closure.
    pub(super) fn used_unseen(&self, declared: &[Declaration<'_>]) -> HashSet<DeclaredAt> {
        let unseen = |d: &&Declaration<'_>| {
            let found = self
                .declared
                .get(&(d.0, d.1, plain(d.2)))
                .copied()
                .flatten();
            found.is_some_and(|id| self.unseen.contains(&id))
        };
        let owned = |d: &Declaration<'_>| (d.0.to_string(), d.1, d.2.to_string());
        declared.iter().filter(unseen).map(owned).collect()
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

    /// The types that are compared as a whole, by what `#[derive(PartialEq)]`
    /// puts in place and by what is printed about the values.
    /// Operation: filter, own call in the closure.
    pub(super) fn compared(&self) -> ContextRefs {
        let owner = |symbol: &str| owner_of(symbol).map(str::to_string);
        let of_comparison = |used: &HashSet<SymbolId>| {
            let symbols = used.iter().map(|id| self.index.symbol(*id));
            let compares = |s: &&str| s.contains("PartialEq<") && s.ends_with("]eq().");
            symbols.filter(compares).filter_map(owner).collect()
        };
        let mut compared = ContextRefs {
            production: of_comparison(&self.production),
            tests: of_comparison(&self.tests),
        };
        compared.merge(&self.compared);
        compared
    }
}
