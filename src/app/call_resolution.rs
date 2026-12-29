//! What an own call reaches, decided once for every reader: leaf
//! reclassification, `qual:recursive` and the `dot` call graph. A call is
//! read as its imports write it (`FunctionAnalysis.call_paths`), its path
//! names a module (`crate::`/`self::`/`super::` say where it starts, the
//! module tree says which file a module is), and the function it reaches is
//! the one that module declares under the item's name.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::reachability::{Module, ModulePlaces};
use crate::app::call_modules::{
    is_unplaced, module_segments, modules_of, named_module, names_a_foreign_function,
};

/// What an own call reaches, functions given by their index in the results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Nothing analysed: an `extern` function, a re-export of `std`, a
    /// name no analysed function has (what a macro writes, a parameter).
    Nothing,
    /// What the module its path names declares under the item's name.
    Exact(Vec<usize>),
    /// What a module of that name in the caller's crate declares: a module a
    /// `use` the path does not show brings in.
    Imported(Vec<usize>),
    /// Every function of the item's name: a method call, whose receiver's
    /// type is not known, or a path through a re-export.
    Guess(Vec<usize>),
}

impl Target {
    /// The functions it certainly reaches: all of an exact or imported
    /// target, a guess only where one function has that name.
    /// Operation: match.
    pub(crate) fn certain(&self) -> &[usize] {
        match self {
            Self::Exact(found) | Self::Imported(found) => found,
            Self::Guess(found) if found.len() == 1 => found,
            Self::Guess(_) | Self::Nothing => &[],
        }
    }
}

/// The functions callable from anywhere by the item names a call ends in,
/// and the modules each function stands in.
pub(crate) struct Resolver<'m> {
    modules: &'m ModulePlaces,
    /// Each function callable from anywhere by `name` (free), `Type::name`
    /// and `.name()` (a method taking `self`).
    by_item: HashMap<String, Vec<usize>>,
    /// The modules each function stands in, by its index.
    stands: Vec<Vec<Module>>,
    /// Every function by where its name stands.
    by_place: HashMap<(String, usize, usize), usize>,
    /// The type of each function's `impl`, as written, by its index.
    parents: Vec<Option<String>>,
    /// Every name a module has somewhere: a segment in capitals is a module
    /// where one is called so (`mod Inner;`), a type otherwise.
    module_names: HashSet<String>,
    /// The functions of traits and trait `impl`s, by name: what `Self::x`
    /// may reach beside an inherent `x`.
    of_traits: HashMap<String, Vec<usize>>,
}

/// The names a call can end in for `f`: a free function's name, a method's
/// type and name and `.name()` if it takes `self`; raw names without `r#`.
/// Operation: string building.
pub(crate) fn item_spellings(f: &FunctionAnalysis) -> Vec<String> {
    let name = f.name.trim_start_matches("r#");
    match f.parent_type.as_deref() {
        None => vec![name.to_string()],
        Some(parent) => {
            let bare = parent.split('<').next().unwrap_or(parent).trim();
            let method = f.has_receiver.then(|| format!(".{name}()"));
            std::iter::once(format!("{bare}::{name}"))
                .chain(method)
                .collect()
        }
    }
}

/// A call's path with `Self::` written as the caller's type (`S::b`).
/// Operation: prefix replacement.
fn with_own_type(path: &str, caller: &FunctionAnalysis) -> String {
    let own = caller.parent_type.as_deref();
    match (path.strip_prefix("Self::"), own) {
        (Some(rest), Some(own)) => {
            let bare = own.split('<').next().unwrap_or(own).trim();
            format!("{bare}::{rest}")
        }
        _ => path.to_string(),
    }
}

/// A path without the arguments of its segments, and the segment in front of
/// the name with them, if it has any: `G<u8>::mk` → (`G::mk`, `G<u8>`).
/// `None` where an argument holds `::` (`G<a::B>`), which splitting at `::`
/// cannot take apart.
/// Operation: segment scan.
fn without_type_arguments(path: &str) -> Option<(String, Option<String>)> {
    let segments: Vec<&str> = path.split("::").collect();
    let balanced = |s: &&str| s.matches('<').count() == s.matches('>').count();
    if !segments.iter().all(balanced) {
        return None;
    }
    let plain = |s: &&str| s.split('<').next().unwrap_or(s).to_string();
    let typed = segments
        .len()
        .checked_sub(2)
        .map(|at| segments[at])
        .filter(|s| s.contains('<'));
    Some((
        segments.iter().map(plain).collect::<Vec<_>>().join("::"),
        typed.map(str::to_string),
    ))
}

/// A path without the roots it starts from (`crate::m::g` → `m::g`).
/// Operation: prefix stripping.
fn without_roots(path: &str) -> &str {
    let mut rest = path;
    while let Some(next) = ["crate::", "self::", "super::"]
        .iter()
        .find_map(|root| rest.strip_prefix(root))
    {
        rest = next;
    }
    rest
}

impl<'m> Resolver<'m> {
    /// Index the functions callable from anywhere. A function declared in a
    /// body is reached by a call that sees it, never by its name.
    /// Operation: one pass, own calls in closures.
    pub(crate) fn of(results: &[FunctionAnalysis], modules: &'m ModulePlaces) -> Self {
        let (spellings, stands_in) = (item_spellings, modules_of);
        let mut by_item: HashMap<String, Vec<usize>> = HashMap::new();
        let mut of_traits: HashMap<String, Vec<usize>> = HashMap::new();
        let stands: Vec<Vec<Module>> = results.iter().map(|f| stands_in(f, modules)).collect();
        results.iter().enumerate().for_each(|(i, f)| {
            if f.enclosing.is_none() {
                spellings(f)
                    .into_iter()
                    .for_each(|s| by_item.entry(s).or_default().push(i));
            }
            if f.enclosing.is_none() && f.is_trait_impl {
                let name = f.name.trim_start_matches("r#").to_string();
                of_traits.entry(name).or_default().push(i);
            }
        });
        let by_place = results
            .iter()
            .enumerate()
            .map(|(i, f)| ((f.file.clone(), f.line, f.column), i))
            .collect();
        let parents = results.iter().map(|f| f.parent_type.clone()).collect();
        let module_names = stands
            .iter()
            .flatten()
            .flat_map(|(_, path)| path.iter().cloned())
            .collect();
        Self {
            modules,
            by_item,
            stands,
            by_place,
            parents,
            module_names,
            of_traits,
        }
    }

    /// The function whose name stands at `place` in `file`.
    /// Operation: lookup.
    pub(crate) fn placed(&self, file: &str, (line, column): (usize, usize)) -> Option<usize> {
        self.by_place
            .get(&(file.to_string(), line, column))
            .copied()
    }

    /// The type of the `impl` of function `index`, as written.
    /// Operation: lookup.
    pub(crate) fn parent(&self, index: usize) -> Option<&str> {
        self.parents.get(index).and_then(Option::as_deref)
    }

    /// Where `caller` (at `index`) stands.
    /// Operation: lookup.
    pub(crate) fn stands(&self, index: usize) -> &[Module] {
        self.stands.get(index).map_or(&[], Vec::as_slice)
    }

    /// Split a path without its roots into module segments and the item it
    /// names: `left::S::a` → (`left`, `S::a`), `m::a` → (`m`, `a`). A
    /// segment is a module in lower case, or in capitals where a module has
    /// that name; the one in front of the name is a type wherever a function
    /// answers to both (`c32::make`, `Config::from`).
    /// Operation: scan over the segments.
    fn split<'p>(&self, rest: &'p str) -> (Vec<&'p str>, String) {
        let segments: Vec<&str> = rest.split("::").collect();
        let last = segments.len().saturating_sub(1);
        let is_module =
            |s: &&&str| !s.starts_with(char::is_uppercase) || self.module_names.contains(**s);
        // The segment in front of the name is a type where a function answers
        // to both (`Config::from` beside a `mod Config` elsewhere).
        let typed = last > 0
            && self
                .by_item
                .contains_key(&format!("{}::{}", segments[last - 1], segments[last]));
        let modules = segments[..last].iter().take_while(is_module).count();
        let modules = match typed && modules == last {
            true => last - 1,
            false => modules,
        };
        let lower_type = typed && modules == last - 1;
        // The item is a name, or a type and a name (`S::a`).
        let item_from = match lower_type {
            true => last - 1,
            false => modules.max(segments.len().saturating_sub(2)),
        };
        (
            segments[..item_from].to_vec(),
            segments[item_from..].join("::"),
        )
    }

    /// What `call` of `results[caller]` reaches: of the functions its path
    /// names, those of the `impl` its type's arguments name, where it
    /// writes them and one has them (`G::<u8>::mk`).
    /// Integration: a method call or a path, then the arguments.
    pub(crate) fn resolve(&self, caller: usize, f: &FunctionAnalysis, call: &str) -> Target {
        let written = f.call_paths.get(call).map_or(call, String::as_str);
        let (path, typed) = without_type_arguments(written).unwrap_or((call.to_string(), None));
        let path = path.as_str();
        // `Self::` as written: an import of the type may have rewritten it.
        let target = match (path.strip_prefix('.'), call.starts_with("Self::")) {
            (Some(_), _) => self.guessed(path),
            (None, true) => self.of_own_impl(caller, f, call, path),
            (None, false) => self.by_path(caller, path),
        };
        match typed {
            Some(typed) => self.of_impl(target, &typed),
            None => target,
        }
    }

    /// Of `target`, the functions of an `impl` of `typed` (`G<u8>`), where
    /// it has any.
    /// Operation: filter.
    fn of_impl(&self, target: Target, typed: &str) -> Target {
        let compact = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
        let narrow = |found: Vec<usize>| {
            let of_type: Vec<usize> = found
                .iter()
                .copied()
                .filter(|i| self.parent(*i).map(compact).as_deref() == Some(typed))
                .collect();
            match of_type.is_empty() {
                true => found,
                false => of_type,
            }
        };
        match target {
            Target::Exact(found) => Target::Exact(narrow(found)),
            Target::Imported(found) => Target::Imported(narrow(found)),
            Target::Guess(found) => Target::Guess(narrow(found)),
            Target::Nothing => Target::Nothing,
        }
    }

    /// `Self::f`: the `f` of the caller's own `impl` (`G<u8>` for one in
    /// `impl G<u8>`), the one of the caller's module where a type of that
    /// name has one in another module too; where it has none, `f` of its
    /// type, as any path.
    /// Operation: lookup + filters, own call in a closure.
    fn of_own_impl(
        &self,
        caller: usize,
        f: &FunctionAnalysis,
        path: &str,
        through: &str,
    ) -> Target {
        let typed = with_own_type(path, f);
        // Where the type is imported, its path names the module to look in.
        let elsewhere = match through.starts_with("Self::") {
            true => typed.clone(),
            false => through.to_string(),
        };
        let by_path = |typed: &str| self.by_path(caller, typed);
        let own = |i: &&usize| self.parents[**i] == f.parent_type;
        let found = self.by_item.get(&typed).into_iter().flatten();
        let mine: Vec<usize> = found.filter(own).copied().collect();
        let here = |i: &&usize| {
            self.stands(**i)
                .iter()
                .any(|m| self.stands(caller).contains(m))
        };
        let in_module: Vec<usize> = mine.iter().filter(here).copied().collect();
        let found = match (in_module.is_empty(), mine.len()) {
            (false, _) => return Target::Exact(in_module),
            (true, 0) => by_path(&elsewhere),
            (true, 1) => Target::Exact(mine),
            (true, _) if elsewhere != typed => by_path(&elsewhere),
            (true, _) => Target::Guess(mine),
        };
        // An `S::x` in another module may be another `S`'s: the type's own
        // traits may answer `Self::x` as well (`impl Tr for S {}`).
        let name = typed.rsplit("::").next().unwrap_or(&typed);
        let traits = self.of_traits.get(name).map_or(&[][..], Vec::as_slice);
        match found {
            Target::Exact(v) | Target::Imported(v) | Target::Guess(v) if !traits.is_empty() => {
                let mut all = v;
                all.extend(
                    traits
                        .iter()
                        .filter(|i| !all.contains(i))
                        .collect::<Vec<_>>(),
                );
                Target::Guess(all)
            }
            found => found,
        }
    }

    /// A method call: every method of its name, since its receiver's type is
    /// not known.
    /// Operation: lookup.
    fn guessed(&self, method: &str) -> Target {
        let found = self.by_item.get(method).cloned().unwrap_or_default();
        match found.is_empty() {
            true => Target::Nothing,
            false => Target::Guess(found),
        }
    }

    /// A path from `caller`: nothing where its module gives it from outside
    /// or no function has its item's name, otherwise those its module
    /// declares (`narrowed`).
    /// Operation: lookups, own call in a closure.
    fn by_path(&self, caller: usize, path: &str) -> Target {
        let narrow = |segments: &[&str], found| self.narrowed(caller, path, segments, found);
        let own = self.stands(caller);
        let rest = without_roots(path);
        if names_a_foreign_function(path, rest, own, self.modules) {
            return Target::Nothing;
        }
        let (segments, item) = self.split(rest);
        match self.by_item.get(&item) {
            Some(found) if !found.is_empty() => narrow(&segments, found.clone()),
            _ => Target::Nothing,
        }
    }

    /// Of the functions `found` of the item `path` names, those the module
    /// it names declares; else those a module of that name in the caller's
    /// crate declares; else all.
    /// Operation: two filters.
    fn narrowed(&self, caller: usize, path: &str, segments: &[&str], found: Vec<usize>) -> Target {
        let own = self.stands(caller);
        let named: Vec<Module> = own
            .iter()
            .map(|m| named_module(path, m, segments))
            .collect();
        let declares = |i: &&usize| self.stands(**i).iter().any(|m| named.contains(m));
        let exact: Vec<usize> = found.iter().filter(declares).copied().collect();
        if !exact.is_empty() {
            return Target::Exact(exact);
        }
        let modules = module_segments(segments);
        // A file the module tree does not reach may be any crate's module.
        let same_crate = |r: &str, root: &str| r == root || is_unplaced(r) || is_unplaced(root);
        let in_crate = |(root, at): &Module| {
            own.iter().any(|(r, _)| same_crate(r, root)) && at.ends_with(&modules)
        };
        let ends_in = |i: &&usize| !modules.is_empty() && self.stands(**i).iter().any(in_crate);
        let imported: Vec<usize> = found.iter().filter(ends_in).copied().collect();
        match imported.is_empty() {
            true => Target::Guess(found),
            false => Target::Imported(imported),
        }
    }

    /// The item name `call` of `f` ends in, as `by_item` has it.
    /// Operation: path rewriting + split.
    pub(crate) fn item_of(&self, f: &FunctionAnalysis, call: &str) -> String {
        let written = f.call_paths.get(call).map_or(call, String::as_str);
        let path = without_type_arguments(written).map_or(call.to_string(), |(p, _)| p);
        if path.starts_with('.') {
            return path;
        }
        let path = with_own_type(&path, f);
        self.split(without_roots(&path)).1
    }
}
