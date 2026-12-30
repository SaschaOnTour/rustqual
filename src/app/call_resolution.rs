//! What an own call reaches, decided once for every reader: leaf
//! reclassification, `qual:recursive` and the `dot` call graph. A call is
//! read as its imports write it (`FunctionAnalysis.call_paths`), its path
//! names a module (`crate::`/`self::`/`super::` say where it starts, the
//! module tree says which file a module is), and the function it reaches is
//! the one that module declares under the item's name.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::trait_impls::TraitImpls;
use crate::adapters::analyzers::iosp::{FunctionAnalysis, WrittenCall};
use crate::adapters::shared::path_segments;
use crate::adapters::shared::reachability::{Module, ModulePlaces};
use crate::app::call_modules::{
    is_unplaced, module_segments, modules_of, named_module, names_a_foreign_function,
};
use crate::app::call_spellings::{
    item_spellings, with_own_type, without_roots, without_type_arguments, written_as,
};
use crate::app::call_targets::Target;

mod traits;

use traits::{trait_name, Called};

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
    /// The trait of each function of a trait or a trait `impl` through its
    /// imports (`FunctionAnalysis.trait_path`), by its index.
    traits: Vec<Option<String>>,
    /// The names that trait may have, through the imports and as written
    /// (`FunctionAnalysis.trait_spelled`), by its index.
    trait_names: Vec<Option<(String, String)>>,
    /// (type name, trait name) of every trait `impl` written out, empty
    /// ones included.
    trait_impls: TraitImpls,
}

impl<'m> Resolver<'m> {
    /// Index the functions callable from anywhere. A function declared in a
    /// body is reached by a call that sees it, never by its name.
    /// Operation: one pass, own calls in closures.
    pub(crate) fn of(
        results: &[FunctionAnalysis],
        modules: &'m ModulePlaces,
        trait_impls: TraitImpls,
    ) -> Self {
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
        let trait_of = |f: &FunctionAnalysis| f.trait_path.clone();
        let traits = results.iter().map(trait_of).collect();
        let names_of = |f: &FunctionAnalysis| {
            let imported = f.trait_path.as_deref().map(trait_name)?;
            let spelled = f
                .trait_spelled
                .as_deref()
                .map_or(imported.clone(), trait_name);
            Some((imported, spelled))
        };
        let trait_names = results.iter().map(names_of).collect();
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
            traits,
            trait_names,
            trait_impls,
        }
    }

    /// Whether functions `a` and `b` stand in one module.
    /// Operation: comparison.
    pub(crate) fn same_module(&self, a: usize, b: usize) -> bool {
        self.stands(a).iter().any(|m| self.stands(b).contains(m))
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
        let segments = path_segments::segments(rest);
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

    /// What each call `call` of `results[caller]` stands for reaches, one
    /// target per path its imports write it as (`written_as`).
    /// Integration: one resolution per path.
    pub(crate) fn resolve(&self, caller: usize, f: &FunctionAnalysis, call: &str) -> Vec<Target> {
        let one = |written: &WrittenCall| self.resolve_written(caller, f, call, written);
        written_as(f, call).iter().map(one).collect()
    }

    /// What `call` of `results[caller]`, written as `written`, reaches: the
    /// functions its path names, whatever type arguments it writes
    /// (`G::<u8>::mk` reaches every `impl` of `G`), then what a trait it
    /// names, or an inherent `impl` beside a trait's, leaves of them.
    /// Integration: a path, then the trait.
    fn resolve_written(
        &self,
        caller: usize,
        f: &FunctionAnalysis,
        call: &str,
        written: &WrittenCall,
    ) -> Target {
        let target = self.resolve_path(caller, f, call, &written.path);
        let plain = without_type_arguments(&written.path);
        let item = path_segments::segments(&plain)
            .last()
            .map(|s| s.to_string());
        match (written.path.starts_with('.'), &written.of_trait) {
            (true, _) => target,
            (false, Some(named)) => {
                // A trait's `impl` for the type may stand in any module.
                let key = self.item_key(f, &written.path);
                let everywhere = self.by_item.get(&key).map_or(&[][..], Vec::as_slice);
                let item = item.as_deref().unwrap_or(call);
                let spelled = written.trait_spelled.as_deref().unwrap_or(named);
                let owner = key.rsplit_once("::").map(|(owner, _)| trait_name(owner));
                let call = Called { item, owner };
                self.of_trait(target, everywhere, (named, spelled), call)
            }
            (false, None) => self.before_traits(target),
        }
    }

    /// What `call`, written as the path `written`, reaches.
    /// Integration: a method call, `Self::` or a path.
    fn resolve_path(
        &self,
        caller: usize,
        f: &FunctionAnalysis,
        call: &str,
        written: &str,
    ) -> Target {
        let path = without_type_arguments(written);
        let path = path.as_str();
        // `Self::` as written: an import of the type may have rewritten it.
        match (path.strip_prefix('.'), call.starts_with("Self::")) {
            (Some(_), _) => self.guessed(path),
            (None, true) => self.of_own_impl(caller, f, call, path),
            (None, false) => self.by_path(caller, path),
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
        let typed_segments = path_segments::segments(&typed);
        let name = typed_segments.last().copied().unwrap_or(&typed);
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

    /// The item names each path `call` of `f` is written as ends in, as
    /// `by_item` has them, in the order of `resolve`.
    /// Operation: path rewriting + split per path.
    pub(crate) fn item_of(&self, f: &FunctionAnalysis, call: &str) -> Vec<String> {
        let item = |written: &WrittenCall| self.item_key(f, &written.path);
        written_as(f, call).iter().map(item).collect()
    }

    /// The item name the path `written` of a call of `f` ends in, as
    /// `by_item` has it (`S::a` of `crate::m::S::a`, `.a` of a method call).
    /// Operation: path rewriting + split.
    fn item_key(&self, f: &FunctionAnalysis, written: &str) -> String {
        let path = without_type_arguments(written);
        if path.starts_with('.') {
            return path;
        }
        let path = with_own_type(&path, f);
        self.split(without_roots(&path)).1
    }
}
