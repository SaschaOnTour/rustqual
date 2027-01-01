//! What is left open by the places the index does not explain, and the verdict on
//! each declaration.

use std::collections::{HashMap, HashSet};

use super::super::aliases::Aliases;
use super::super::contexts::Place;
use super::super::forms::Form;
use super::super::open_places::{Unexplained, Written};
use super::super::places::{named_places, plain, Named};
use super::super::standing::{standing_names, Standing};
use super::super::symbols::{name_of, package_of};
use super::super::{Declaration, Verdict};
use super::Uses;
use crate::adapters::analyzers::dry::field_uses::FieldAt;
use crate::adapters::shared::reachability::shared_files;
use crate::adapters::shared::workspace::Workspace;
use crate::adapters::source::scip::SymbolId;

impl Uses<'_> {
    /// Integration: the names in question, where they stand, then the answer.
    pub(in super::super) fn verdicts(
        &self,
        parsed: &[(String, String, syn::File)],
        declared: &[Declaration<'_>],
        workspace: &Workspace,
    ) -> HashMap<String, HashMap<(Place, String), Verdict>> {
        let in_question = self.in_question(declared);
        let aliases = Aliases::of(parsed);
        let open = self.unexplained(parsed, &in_question, &aliases, workspace);
        self.settled(declared, &open)
    }

    /// Trivial: lookup.
    fn symbol_of(&self, (file, place, name): Declaration<'_>) -> Option<SymbolId> {
        let found = self.declared.get(&(file, place, plain(name)));
        let found = found.copied().flatten();
        found.filter(|id| !self.index.is_declared_twice(*id))
    }

    /// The names of what production does not use.
    /// Operation: filter, own calls in closures.
    fn in_question<'d>(&self, declared: &[Declaration<'d>]) -> HashSet<&'d str> {
        let is_unused = |d: &&Declaration<'d>| {
            let symbol = self.symbol_of(**d);
            symbol.is_some_and(|id| !self.production.contains(&id))
        };
        let name = |d: &Declaration<'d>| plain(d.2);
        declared.iter().filter(is_unused).map(name).collect()
    }

    /// Those of the `names` that stand somewhere the index does not explain;
    /// not where code no build has stood (`Workspace.absent`).
    /// Operation: one pass over the files, own calls in closures.
    fn unexplained<'n>(
        &self,
        parsed: &[(String, String, syn::File)],
        names: &HashSet<&'n str>,
        aliases: &'n Aliases,
        workspace: &Workspace,
    ) -> Unexplained<'n> {
        let all_names = || {
            let mut names = aliases.names_for(names);
            names.extend(aliases.variants_of(&names, false));
            names
        };
        let names = all_names();
        let standing = |source| standing_names(source, &names, &self.own_macros);
        let known_in = |path: &str, source| {
            let known = self
                .index
                .places(path)
                .map(|o| named_places(source, (self.index, o)));
            known.flatten().unwrap_or_default()
        };
        let explains = |name: &Named<'_>| {
            name.symbol
                .is_none_or(|id| self.explains(id, name.text, aliases))
        };
        let shared = || shared_files(parsed, &workspace.roots);
        let shared = shared();
        let mut open = self.open_anywhere(aliases);
        for (path, source, _) in parsed {
            let standing = standing(source);
            if standing.is_empty() {
                continue;
            }
            let known = known_in(path, source);
            let contexts = self.contexts.get(path.as_str());
            let in_test = |place| contexts.is_some_and(|c| c.in_test(place));
            let forms = |how, form| self.forms_at(path, how, form);
            let is_clear = |name: &&Named<'_>| {
                !shared.contains(path) && !contexts.is_some_and(|c| c.is_ambiguous(name.place))
            };
            let known = known.iter().filter(|name| explains(name)).filter(is_clear);
            let known: HashSet<(Place, &str)> = known.map(|name| (name.place, name.text)).collect();
            let gone = |place| workspace.absent.holds(path, place);
            for (name, how, form) in standing {
                let in_test = match how {
                    Standing::At(place) if known.contains(&(place, name.as_str())) => continue,
                    Standing::At(place) | Standing::InText(place) if gone(place) => continue,
                    Standing::At(place) | Standing::InText(place) => in_test(place),
                    // Also in code no build has: `cargo test --doc` runs the
                    // examples of a `#[cfg(doctest)]` item.
                    Standing::InExample => true,
                };
                let places = match in_test {
                    true => &mut open.in_tests,
                    false => &mut open.in_production,
                };
                places.entry(name).or_default().extend(forms(how, form));
            }
        }
        open
    }

    /// The names that may be used wherever, without standing there.
    /// Operation: three lists, own calls in closures.
    fn open_anywhere<'n>(&self, aliases: &'n Aliases) -> Unexplained<'n> {
        let of_tests = || self.of_tests_in_production().map(|name| (name, Form::Any));
        let mut open = Unexplained {
            in_production: Written::new(),
            in_tests: Written::new(),
            aliases,
        };
        // What `write!` calls stands nowhere.
        let unwritten = || [("write_fmt".to_string(), Form::Member)].into_iter();
        let named = self.named_by_attributes.iter().cloned();
        for (name, form) in named.chain(unwritten()).chain(of_tests()) {
            open.in_production.entry(name).or_default().insert(form);
        }
        open
    }

    /// The names of test code production seems to use. It cannot: in a build
    /// without tests something else has that name.
    /// Operation: intersection, own call in the closure.
    fn of_tests_in_production(&self) -> impl Iterator<Item = String> + '_ {
        let name = |id: &SymbolId| name_of(self.index.symbol(*id)).map(str::to_string);
        self.production
            .intersection(&self.of_tests)
            .filter_map(name)
    }

    /// Whether `text` is the name of the symbol, or another one for it, and that
    /// is declared in the index or comes from a package without declarations
    /// there. One of an analysed package without a declaration is in truth
    /// another one: a file two crates share is indexed for one of them.
    /// Operation: three tests, own call in the closure.
    fn explains(&self, id: SymbolId, text: &str, aliases: &Aliases) -> bool {
        let symbol = self.index.symbol(id);
        let is_foreign = || package_of(symbol).is_some_and(|p| !self.packages.contains(p));
        let mut names = symbol.split(|c: char| !(c.is_alphanumeric() || c == '_'));
        let originals = aliases.originals_of(text);
        names.any(|name| originals.contains(name)) && (self.known.contains(&id) || is_foreign())
    }

    /// How a name is written, given what happens to the field if it is one: in
    /// `s.len = 1` it names no method, and the field is not read.
    /// Operation: one match, own call in the closure.
    fn forms_at(&self, path: &str, how: Standing, form: Form) -> Vec<Form> {
        let is = |place, what| self.is_field_at(path, place, what);
        match (how, form) {
            (Standing::At(place), Form::Member) if is(&place, FieldAt::Filled) => Vec::new(),
            (Standing::At(place), form) if is(&place, FieldAt::Taken) => vec![form, Form::Taken],
            (_, form) => vec![form],
        }
    }

    /// Operation: one verdict each, own calls in closures.
    fn settled(
        &self,
        declared: &[Declaration<'_>],
        open: &Unexplained<'_>,
    ) -> HashMap<String, HashMap<(Place, String), Verdict>> {
        let symbol_of = |d| self.symbol_of(d);
        let may_name =
            |places, id, name: &str| open.may_name(places, self.index.symbol(id), plain(name));
        let is_open = |id, (file, (line, _), name): Declaration<'_>| {
            may_name(&open.in_production, id, name) || self.handed_to_macros.contains(&(file, line))
        };
        let mut verdicts: HashMap<String, HashMap<(Place, String), Verdict>> = HashMap::new();
        for &declaration in declared {
            let Some(id) = symbol_of(declaration) else {
                continue;
            };
            let verdict = if self.production.contains(&id) {
                Verdict::Production
            } else if is_open(id, declaration) {
                Verdict::Unclear
            } else if self.tests.contains(&id) || may_name(&open.in_tests, id, declaration.2) {
                Verdict::Tests
            } else {
                Verdict::Nobody
            };
            let (file, place, name) = declaration;
            let in_file = verdicts.entry(file.to_string()).or_default();
            in_file.insert((place, name.to_string()), verdict);
        }
        verdicts
    }
}
