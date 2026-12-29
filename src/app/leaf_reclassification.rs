//! Leaf reclassification: a violation whose own calls all target safe
//! functions is an operation. A call that sees a function declared in a body
//! is resolved by where it stands (`FunctionAnalysis.local_calls`); every
//! other call by how it is written, against the functions callable from
//! anywhere, each spelled as its kind allows: a free function by its name,
//! a method by its type and name, `.name()` if it takes `self`.

use std::collections::HashSet;

use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};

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
    let mut spellings = vec![f.qualified_name.clone()];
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
/// Operation: walk over the leading module segments.
pub(crate) fn resolved<'a>(spelled: &'a str, known: &HashSet<String>) -> Option<&'a str> {
    let mut rest = spelled;
    loop {
        if known.contains(rest) {
            return Some(rest);
        }
        let (front, after) = rest.split_once("::")?;
        if front.starts_with(char::is_uppercase) {
            return None;
        }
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

/// What a call can be excused by, in one round of leaf reclassification.
#[derive(Default)]
struct Excuses {
    /// Spellings of every function callable from anywhere, safe or not.
    known: HashSet<String>,
    /// Spellings of safe functions callable from anywhere.
    anywhere: HashSet<String>,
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

impl Excuses {
    /// Collect the spellings of one round. A function declared in a body is
    /// reached by a call that sees it, never by its spelling.
    /// Operation: one pass over the results, own calls in closures.
    fn of(results: &[FunctionAnalysis]) -> Self {
        let (spellings, typed) = (call_spellings, typed_spelling);
        let mut excuses = Self {
            known: known_spellings(results),
            ..Self::default()
        };
        results.iter().for_each(|f| {
            let violates = matches!(f.classification, Classification::Violation { .. });
            if !violates {
                excuses.safe.insert((f.file.clone(), f.line, f.column));
            }
            match (f.enclosing.is_some(), violates) {
                (true, _) => {}
                (false, true) => excuses.contested.extend(typed(f)),
                (false, false) => {
                    excuses.anywhere.extend(spellings(f));
                    excuses.qualified.insert(f.qualified_name.clone());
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

    /// Whether the own call `call` of `caller`, which its spelling resolves,
    /// targets a safe function: one callable from anywhere, or a method of
    /// a type declared in a body that the call sees.
    /// Operation: set lookups, own calls in closures.
    fn excuse(&self, caller: &FunctionAnalysis, call: &String) -> bool {
        let safe = |place: &(usize, usize)| self.all_safe(&caller.file, &[*place]);
        let mut local = caller
            .local_calls
            .iter()
            .filter(|l| !l.only && l.name == *call);
        let seen_safe = local.any(|l| l.places.iter().any(safe));
        let spelled = as_spelled(call, caller);
        let Some(end) = resolved(&spelled, &self.known) else {
            return seen_safe;
        };
        seen_safe
            || self.anywhere.contains(end)
                && (!self.contested.contains(end) || self.qualified.contains(end))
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

/// Reclassify Violations whose own calls all target safe functions.
/// Safe = any non-Violation (Operations, Trivials, and Integrations). A
/// call that sees a function declared in a body is excused by that function
/// alone, every other one by a function callable from anywhere (`Excuses`).
/// Iterates until stable to handle cascading reclassification.
/// Operation: loop + set operations, own calls in closures.
pub(crate) fn apply_leaf_reclassification(results: &mut [FunctionAnalysis]) {
    let collect = Excuses::of;
    loop {
        let excuses = collect(results);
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
