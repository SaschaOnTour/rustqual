//! Leaf reclassification: a violation whose own calls all target safe
//! functions is an operation. A call that sees a function declared in a body
//! is resolved by where it stands (`FunctionAnalysis.local_calls`); every
//! other call by how it is written, against the functions callable from
//! anywhere, each spelled as its kind allows: a free function by its name,
//! a method by its type and name, `.name()` if it takes `self`. A module a
//! call goes through must be one its target stands in, and a call that
//! reaches no analysed function calls nothing judged here.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};
use crate::adapters::shared::reachability::{Module, ModulePlaces};
use crate::app::call_modules::{
    is_unplaced, module_segments, modules_of, named_module, names_a_foreign_function,
    without_generics,
};

/// Where a function's name stands: file, line, column.
type Place = (String, usize, usize);

/// How a call to `f` can be written: a free function's name and qualified
/// name; a method's qualified name and its type and name without the
/// modules around (`typed_spelling`), and `.name()` if it takes `self`. A
/// free function is never called as a method, a method never by its bare
/// name.
/// Operation: string building, own call in a closure.
pub(crate) fn call_spellings(f: &FunctionAnalysis) -> Vec<String> {
    let typed = |f: &FunctionAnalysis| typed_spelling(f);
    let mut spellings = vec![without_generics(&f.qualified_name)];
    match f.parent_type {
        None => spellings.push(f.name.clone()),
        Some(_) => {
            spellings.extend(typed(f));
            spellings.extend(f.has_receiver.then(|| format!(".{}()", f.name)));
        }
    }
    spellings
}

/// A call as the spellings of `call_spellings` compare it: without the
/// roots it starts from (`crate::m::g` → `m::g`), `Self::g` as the caller's
/// type writes it (`S::g`).
/// Operation: prefix stripping.
pub(crate) fn as_spelled(call: &str, caller: &FunctionAnalysis) -> String {
    let mut rest = call;
    while let Some(next) = ["crate::", "self::", "super::"]
        .iter()
        .find_map(|root| rest.strip_prefix(root))
    {
        rest = next;
    }
    let own = caller.parent_type.as_deref();
    match (rest.strip_prefix("Self::"), own) {
        (Some(name), Some(own)) => {
            let bare = own.split('<').next().unwrap_or(own).trim();
            format!("{bare}::{name}")
        }
        _ => rest.to_string(),
    }
}

/// The spellings of every function callable from anywhere, safe or not.
/// Operation: one pass, own call in a closure.
pub(crate) fn known_spellings(results: &[FunctionAnalysis]) -> HashSet<String> {
    let spellings = |f: &FunctionAnalysis| call_spellings(f);
    let anywhere = results.iter().filter(|f| f.enclosing.is_none());
    anywhere.flat_map(spellings).collect()
}

/// The longest end of `spelled` that a function answers to (`known`): `A::g`
/// of `x::A::g`, `g` of `m::g` where `m` is a file, whose name a qualified
/// name leaves out. Only modules are cut off, never a type (by the naming
/// convention, a segment in capitals): `Ext::connect` is no free `connect`,
/// and `x::A::g` means the method `A::g` even where a free `g` exists.
/// Integration: delegates to `resolved_by`.
pub(crate) fn resolved<'a>(spelled: &'a str, known: &HashSet<String>) -> Option<&'a str> {
    resolved_by(spelled, |rest, _| known.contains(rest)).map(|(end, _)| end)
}

/// The longest end of `spelled` that `answers` accepts, given the module
/// segments cut off in front of it, with those segments. Only modules are
/// cut off, never a type (a segment in capitals).
/// Operation: walk over the leading module segments.
fn resolved_by(
    spelled: &str,
    mut answers: impl FnMut(&str, &[&str]) -> bool,
) -> Option<(&str, Vec<&str>)> {
    let mut rest = spelled;
    let mut cut: Vec<&str> = Vec::new();
    loop {
        if answers(rest, &cut) {
            return Some((rest, cut));
        }
        let (front, after) = rest.split_once("::")?;
        if front.starts_with(char::is_uppercase) {
            return None;
        }
        cut.push(front);
        rest = after;
    }
}

/// A method's type and name without the modules around (`A::g` for
/// `m::A::g`), as a call inside `m`, or one after `use m::A`, writes it.
/// Operation: string slicing.
fn typed_spelling(f: &FunctionAnalysis) -> Option<String> {
    f.parent_type.as_deref().map(|t| {
        let bare = t.split('<').next().unwrap_or(t);
        format!("{bare}::{}", f.name)
    })
}

/// A function a spelling may mean: the modules it stands in, and whether it
/// is safe.
type Candidate = (Vec<Module>, bool);

/// What a call can be excused by, in one round of leaf reclassification.
struct Excuses<'m> {
    /// Which module each file is, and the foreign names of a module.
    modules: &'m ModulePlaces,
    /// Every function callable from anywhere by each of its spellings.
    places: HashMap<String, Vec<Candidate>>,
    /// Type-and-name spellings a violating function has too. A safe
    /// function's typed spelling (`A::g` for `m::A::g`) excuses a call only
    /// where no `A::g` violates; one that is a safe function's qualified name
    /// as well excuses it anyway, since which file's type a call means
    /// cannot be told.
    contested: HashSet<String>,
    /// Qualified names of safe functions callable from anywhere.
    qualified: HashSet<String>,
    /// Where the safe functions stand, those declared in a body among them.
    safe: HashSet<Place>,
}

impl<'m> Excuses<'m> {
    /// Collect the spellings of one round. A function declared in a body is
    /// reached by a call that sees it, never by its spelling.
    /// Operation: one pass over the results, own calls in closures.
    fn of(results: &[FunctionAnalysis], modules: &'m ModulePlaces) -> Self {
        let (spellings, typed) = (call_spellings, typed_spelling);
        let mut excuses = Self {
            modules,
            places: HashMap::new(),
            contested: HashSet::new(),
            qualified: HashSet::new(),
            safe: HashSet::new(),
        };
        results.iter().for_each(|f| {
            let violates = matches!(f.classification, Classification::Violation { .. });
            if !violates {
                excuses.safe.insert((f.file.clone(), f.line, f.column));
            }
            if f.enclosing.is_none() {
                let candidate = (modules_of(f, modules), !violates);
                spellings(f).into_iter().for_each(|spelling| {
                    let places = excuses.places.entry(spelling).or_default();
                    places.push(candidate.clone());
                });
            }
            match (f.enclosing.is_some(), violates) {
                (true, _) => {}
                (false, true) => excuses.contested.extend(typed(f)),
                (false, false) => {
                    excuses
                        .qualified
                        .insert(without_generics(&f.qualified_name));
                }
            }
        });
        excuses
    }

    /// Whether `places` in `file` are all safe functions.
    /// Operation: set lookups.
    fn all_safe(&self, file: &str, places: &[(usize, usize)]) -> bool {
        let at = |&(line, column): &(usize, usize)| (file.to_string(), line, column);
        places.iter().all(|place| self.safe.contains(&at(place)))
    }

    /// Any safe function of all that answer the longest end of `spelled`,
    /// in whatever module (a call through a re-export or a module the tree
    /// walk does not know), unless that spelling is contested; `None` where
    /// no function answers any end of it.
    /// Operation: own call in closures, set lookups.
    fn any_safe_answer(&self, spelled: &str) -> Option<bool> {
        let (end, _) = resolved_by(spelled, |rest, _| self.places.contains_key(rest))?;
        let found = self.places.get(end).into_iter().flatten();
        let any_safe = found.into_iter().any(|(_, safe)| *safe);
        Some(any_safe && (!self.contested.contains(end) || self.qualified.contains(end)))
    }

    /// Whether the own call `call` of `caller` reaches a safe function by
    /// its spelling: one the module it names declares under that spelling,
    /// which the path there means, else one of that spelling anywhere, since
    /// the module may re-export it (`any_safe_answer`).
    /// `None` where it calls nothing judged here: no analysed function
    /// answers it, or a module of the workspace gives it from outside.
    /// Operation: set lookups, own calls in closures.
    fn spelled_safe(&self, caller: &FunctionAnalysis, call: &str) -> Option<bool> {
        let spelled = as_spelled(call, caller);
        let own = modules_of(caller, self.modules);
        if names_a_foreign_function(call, &spelled, &own, self.modules) {
            return None;
        }
        let (end, cut) = resolved_by(&spelled, |rest, _| self.places.contains_key(rest))?;
        let found: Vec<&Candidate> = self.places.get(end).into_iter().flatten().collect();
        // A method call says nothing of its receiver's module.
        if !end.starts_with('.') {
            if let Some(safe) = by_module(call, &own, &cut, &found) {
                return Some(safe);
            }
        }
        self.any_safe_answer(&spelled)
    }

    /// Whether the own call `call` of `caller` targets a safe function: a
    /// local one the call sees, or one its spelling reaches (`spelled_safe`).
    /// A call that reaches neither an analysed function nor a local one
    /// calls nothing judged here.
    /// Operation: set lookups, own calls in closures.
    fn excuse(&self, caller: &FunctionAnalysis, call: &String) -> bool {
        let safe = |place: &(usize, usize)| self.all_safe(&caller.file, &[*place]);
        let local: Vec<_> = caller
            .local_calls
            .iter()
            .filter(|l| !l.only && l.name == *call)
            .collect();
        let seen_safe = local.iter().any(|l| l.places.iter().any(safe));
        let spelled = |call: &str| self.spelled_safe(caller, call);
        seen_safe || spelled(call).unwrap_or(local.is_empty())
    }

    /// Whether every call of `caller` targets a safe function.
    /// Operation: two scans, own calls in closures.
    fn excuses_all(&self, caller: &FunctionAnalysis) -> bool {
        let mut resolved = caller.local_calls.iter().filter(|l| l.only);
        resolved.all(|l| self.all_safe(&caller.file, &l.places))
            && caller
                .own_calls
                .iter()
                .all(|call| self.excuse(caller, call))
    }
}

/// Whether the functions a path `call` names by its modules are safe: those
/// the module it names declares (the caller's, or the one `crate::`/
/// `self::`/`super::` start from, or the crate root's, with the modules cut
/// off in front), all of them; else those of the caller's crate standing in
/// a module the cut segments end (a module a `use` brings in, `clip::render`
/// after `use crate::clip`), any of them. `None` where it names none: the
/// module re-exports what it gives.
/// Operation: two filters, own calls in closures.
fn by_module(call: &str, own: &[Module], cut: &[&str], found: &[&Candidate]) -> Option<bool> {
    let modules = module_segments(cut);
    let mut named: Vec<Module> = own.iter().map(|m| named_module(call, m, cut)).collect();
    // A bare name is no function of the crate root.
    let from_root = own.iter().map(|(root, _)| (root.clone(), modules.clone()));
    named.extend(from_root.filter(|_| !modules.is_empty()));
    let declares = |(at, _): &&&Candidate| at.iter().any(|m| named.contains(m));
    let mine: Vec<&&Candidate> = found.iter().filter(declares).collect();
    if !mine.is_empty() {
        return Some(mine.iter().all(|(_, safe)| *safe));
    }
    // A file the module tree does not reach may be any crate's module.
    let same_crate = |r: &str, root: &str| r == root || is_unplaced(r) || is_unplaced(root);
    let in_crate = |(root, path): &Module| {
        own.iter().any(|(r, _)| same_crate(r, root)) && path.ends_with(&modules)
    };
    let ends_in = |(at, _): &&&Candidate| !modules.is_empty() && at.iter().any(in_crate);
    let imported: Vec<&&Candidate> = found.iter().filter(ends_in).collect();
    (!imported.is_empty()).then(|| imported.iter().any(|(_, safe)| *safe))
}

/// Reclassify Violations whose own calls all target safe functions.
/// Safe = any non-Violation (Operations, Trivials, and Integrations). A
/// call that sees a function declared in a body is excused by that function
/// alone, every other one by a function callable from anywhere (`Excuses`).
/// Iterates until stable to handle cascading reclassification.
/// Operation: loop + set operations, own calls in closures.
pub(crate) fn apply_leaf_reclassification(
    results: &mut [FunctionAnalysis],
    modules: &ModulePlaces,
) {
    let collect = Excuses::of;
    loop {
        let excuses = collect(results, modules);
        let mut changed = false;
        results.iter_mut().for_each(|fa| {
            if matches!(fa.classification, Classification::Violation { .. })
                && excuses.excuses_all(fa)
            {
                // Its calls stay: excused is not gone, and the module
                // cohesion check and `dot` follow them.
                fa.classification = Classification::Operation;
                fa.severity = None;
                fa.effort_score = None;
                changed = true;
            }
        });

        if !changed {
            break;
        }
    }
}
