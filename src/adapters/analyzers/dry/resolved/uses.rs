//! Who uses which symbol of an index, and for which names that is all there is
//! to know.

use std::collections::{HashMap, HashSet};

use super::aliases::Aliases;
use super::contexts::{FileContexts, Place};
use super::forms::Form;
use super::meaning::can_mean;
use super::places::{named_places, plain, Named};
use super::standing::{standing_names, Standing};
use super::{Declaration, Verdict};
use crate::adapters::analyzers::dry::macro_reach::collect_macro_bodies;
use crate::adapters::shared::reachability::shared_files;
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
    /// The places that may mean something else as well, by file.
    ambiguous: HashSet<(&'a str, Place)>,
    /// The packages of `known`.
    packages: HashSet<&'a str>,
    /// Functions an attribute macro gets to see, by file and line.
    handed_to_macros: HashSet<(&'a str, usize)>,
    named_by_attributes: HashSet<(String, Form)>,
    own_macros: HashSet<String>,
    pub(super) outdated: Vec<String>,
    pub(super) fitting: usize,
}

/// Names with a place the index says nothing about.
struct Unexplained<'n> {
    /// And how they are written there.
    names: HashMap<String, HashSet<Form>>,
    aliases: &'n Aliases,
}

impl Unexplained<'_> {
    /// Whether one of the open places can mean the symbol, by its name, another
    /// one a `use` gives it, or that of an imported variant. Nothing is a member
    /// of a variant, and behind a module stands only one that a `pub use` exports.
    /// Operation: two searches, own calls in closures.
    fn may_name(&self, symbol: &str, name: &str) -> bool {
        let fits = |form: &Form| can_mean(form, symbol, self.aliases);
        let names = || self.aliases.names_for(&HashSet::from([name]));
        let names = names();
        let variants = |exported| self.aliases.variants_of(&names, exported);
        let written = |name: &&str| self.names.get(*name).into_iter().flatten();
        let is_variant = |name: &&str, form: &Form| match form {
            Form::Around => false,
            Form::Of(_) => variants(true).contains(name),
            _ => true,
        };
        let mut of_variants = variants(false)
            .into_iter()
            .filter(|_| symbol.ends_with('#'));
        names.iter().flat_map(written).any(fits)
            || of_variants.any(|name| written(&name).any(|f| is_variant(&name, f) && fits(f)))
    }
}

impl<'a> Uses<'a> {
    /// Operation: one pass over the files, own calls in closures.
    pub(super) fn of(
        index: &'a ScipIndex,
        parsed: &'a [(String, String, syn::File)],
        cfg_test_files: &HashSet<String>,
    ) -> Self {
        let mut uses = Self {
            index,
            production: HashSet::new(),
            tests: HashSet::new(),
            declared: HashMap::new(),
            known: HashSet::new(),
            of_tests: HashSet::new(),
            ambiguous: HashSet::new(),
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
            let mut add = |names: &[Named<'a>]| uses.add_file(path, names, &contexts(path, file));
            match named_places(source, occurrences) {
                Some(names) => {
                    add(&names);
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
        let is_ambiguous = |n: &&Named<'_>| contexts.is_ambiguous(n.place);
        let ambiguous = names.iter().filter(is_ambiguous).map(|n| (path, n.place));
        self.ambiguous.extend(ambiguous);
        let used = names.iter().filter(|n| !n.defines && !in_use(n.place));
        for name in used {
            if let Some(id) = name.symbol {
                self.add_use(id, &around(name.place), in_test(name.place));
            }
        }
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
        let parent = || self.index.find(parent_of(self.index.symbol(id))?);
        let used = [Some(id), parent()].into_iter().flatten();
        let used: Vec<SymbolId> = used.filter(|id| !around.contains(id)).collect();
        match in_test {
            true => self.tests.extend(used),
            false => self.production.extend(used),
        }
    }

    /// Integration: the names in question, where they stand, then the answer.
    pub(super) fn verdicts(
        &self,
        parsed: &[(String, String, syn::File)],
        declared: &[Declaration<'_>],
    ) -> HashMap<String, HashMap<(usize, String), Verdict>> {
        let in_question = self.in_question(declared);
        let aliases = Aliases::of(parsed);
        let open = self.unexplained(parsed, &in_question, &aliases);
        self.settled(declared, &open)
    }

    /// Trivial: lookup.
    fn symbol_of(&self, (file, line, name): Declaration<'_>) -> Option<SymbolId> {
        let found = self.declared.get(&(file, line, plain(name)));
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

    /// Those of the `names` that stand somewhere the index does not explain.
    /// Operation: one pass over the files, own calls in closures.
    fn unexplained<'n>(
        &self,
        parsed: &[(String, String, syn::File)],
        names: &HashSet<&'n str>,
        aliases: &'n Aliases,
    ) -> Unexplained<'n> {
        let all_names = || {
            let mut names = aliases.names_for(names);
            names.extend(aliases.variants_of(&names, false));
            names
        };
        let names = all_names();
        let standing = |source| standing_names(source, &names, &self.own_macros);
        let known_in = |path: &str, source| {
            let known = self.index.places(path).map(|o| named_places(source, o));
            known.flatten().unwrap_or_default()
        };
        let explains = |name: &Named<'_>| {
            name.symbol
                .is_none_or(|id| self.explains(id, name.text, aliases))
        };
        let shared = || shared_files(parsed);
        let shared = shared();
        let of_tests = || self.of_tests_in_production().map(|name| (name, Form::Any));
        let mut open = Unexplained {
            names: HashMap::new(),
            aliases,
        };
        // What `write!` calls stands nowhere.
        let unwritten = || [("write_fmt".to_string(), Form::Member)].into_iter();
        let named = self.named_by_attributes.iter().cloned();
        for (name, form) in named.chain(unwritten()).chain(of_tests()) {
            open.names.entry(name).or_default().insert(form);
        }
        for (path, source, _) in parsed {
            let standing = standing(source);
            if standing.is_empty() {
                continue;
            }
            let known = known_in(path, source);
            let is_clear = |name: &&Named<'_>| {
                !shared.contains(path) && !self.ambiguous.contains(&(path.as_str(), name.place))
            };
            let known = known.iter().filter(|name| explains(name)).filter(is_clear);
            let known: HashSet<(Place, &str)> = known.map(|name| (name.place, name.text)).collect();
            for (name, how, form) in standing {
                match how {
                    Standing::At(place) if known.contains(&(place, name.as_str())) => continue,
                    Standing::At(_) | Standing::InText => {
                        open.names.entry(name).or_default().insert(form)
                    }
                };
            }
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

    /// Operation: one verdict each, own calls in closures.
    fn settled(
        &self,
        declared: &[Declaration<'_>],
        open: &Unexplained<'_>,
    ) -> HashMap<String, HashMap<(usize, String), Verdict>> {
        let symbol_of = |d| self.symbol_of(d);
        let leaves_open = |id, name: &str| open.may_name(self.index.symbol(id), name);
        let is_open = |id, (file, line, name): Declaration<'_>| {
            leaves_open(id, plain(name)) || self.handed_to_macros.contains(&(file, line))
        };
        let mut verdicts: HashMap<String, HashMap<(usize, String), Verdict>> = HashMap::new();
        for &declaration in declared {
            let Some(id) = symbol_of(declaration) else {
                continue;
            };
            let verdict = if self.production.contains(&id) {
                Verdict::Production
            } else if is_open(id, declaration) {
                Verdict::Unclear
            } else if self.tests.contains(&id) {
                Verdict::Tests
            } else {
                Verdict::Nobody
            };
            let (file, line, name) = declaration;
            let in_file = verdicts.entry(file.to_string()).or_default();
            in_file.insert((line, name.to_string()), verdict);
        }
        verdicts
    }
}

/// The package in `<scheme> <manager> <package> <version> <path>`.
/// Operation: split and match, no own calls.
fn package_of(symbol: &str) -> Option<&str> {
    let parts: Vec<&str> = symbol.split(' ').collect();
    match parts.as_slice() {
        [_, _, package, _, _, ..] => Some(package),
        _ => None,
    }
}

/// The type a symbol is a member of: `lib/Shape#` for `lib/Shape#Circle#`.
/// Operation: cut off the last part, no own calls.
fn parent_of(symbol: &str) -> Option<&str> {
    let member = symbol.trim_end_matches(['#', '.']);
    member.rfind('#').map(|end| &symbol[..=end])
}

/// The name of a symbol: `new` for `lib/shape/impl#[Shape]new().`
/// Operation: split, no own calls.
fn name_of(symbol: &str) -> Option<&str> {
    let mut names = symbol.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'));
    names.find(|name| !name.is_empty())
}
