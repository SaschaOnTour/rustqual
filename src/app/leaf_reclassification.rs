//! Leaf reclassification: a violation whose own calls all target safe
//! functions is an operation. Where a call stands decides what it can mean:
//! a function declared in a body is callable there alone and hides its
//! namesakes there, and a call `A::g` is excused only where no `A::g`
//! violates.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};

/// Where a function is declared: file, line and column of its name.
type Scope = (String, usize, usize);

/// How a call to `f` can be written: its name, its qualified name, its type
/// and name without the modules around (`typed_spelling`), and a method call.
/// Operation: string building, own call in a closure.
pub(crate) fn call_spellings(f: &FunctionAnalysis) -> Vec<String> {
    let typed = |f: &FunctionAnalysis| typed_spelling(f);
    [
        f.name.clone(),
        f.qualified_name.clone(),
        format!(".{}()", f.name),
    ]
    .into_iter()
    .chain(typed(f))
    .collect()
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
    /// Spellings of the safe functions declared in each body.
    safe_in_body: HashMap<Scope, HashSet<String>>,
    /// Spellings of all functions declared in each body: there they hide
    /// the namesakes outside.
    declared_in_body: HashMap<Scope, HashSet<String>>,
}

impl Excuses {
    /// Collect the spellings of one round.
    /// Operation: one pass over the results, own calls in closures.
    fn of(results: &[FunctionAnalysis]) -> Self {
        let (spellings, typed, scope_of) = (call_spellings, typed_spelling, callable_in);
        // A free function declared in a body is never called as a method.
        let local = |f: &FunctionAnalysis| {
            let free = f.parent_type.is_none();
            let all = spellings(f).into_iter();
            all.filter(move |s| !(free && s.starts_with('.')))
        };
        let mut excuses = Self::default();
        results.iter().for_each(|f| {
            let violates = matches!(f.classification, Classification::Violation { .. });
            match (scope_of(f), violates) {
                (None, true) => excuses.contested.extend(typed(f)),
                (None, false) => {
                    excuses.anywhere.extend(spellings(f));
                    excuses.qualified.insert(f.qualified_name.clone());
                }
                (Some(scope), _) => {
                    let declared = excuses.declared_in_body.entry(scope.clone()).or_default();
                    declared.extend(local(f));
                    if !violates {
                        let safe = excuses.safe_in_body.entry(scope).or_default();
                        safe.extend(local(f));
                    }
                }
            }
        });
        excuses
    }

    /// Whether `call`, standing in the body `scope`, targets a safe function.
    /// Operation: set lookups.
    fn excuse(&self, scope: &Scope, call: &String) -> bool {
        let declared_here = self
            .declared_in_body
            .get(scope)
            .is_some_and(|d| d.contains(call));
        match declared_here {
            true => self
                .safe_in_body
                .get(scope)
                .is_some_and(|s| s.contains(call)),
            false => {
                self.anywhere.contains(call)
                    && (!self.contested.contains(call) || self.qualified.contains(call))
            }
        }
    }
}

/// The body a call to `f` can stand in, for a function declared in a body:
/// that of its outermost function. `None` for a function callable from
/// anywhere.
/// Operation: one projection.
fn callable_in(f: &FunctionAnalysis) -> Option<Scope> {
    let at = |line, column| (f.file.clone(), line, column);
    f.enclosing.as_ref().map(|e| at(e.line, e.column))
}

/// The body `f`'s own calls stand in: its outermost function's.
/// Operation: one fallback.
fn calling_from(f: &FunctionAnalysis) -> Scope {
    let own = || (f.file.clone(), f.line, f.column);
    callable_in(f).unwrap_or_else(own)
}

/// Reclassify Violations whose own calls all target safe functions.
/// Safe = any non-Violation (Operations, Trivials, and Integrations). A
/// function declared in a body is safe only for the calls in that body: a
/// local `fn b() {}` excuses no call to a `b` elsewhere, and there it hides
/// a `b` outside (`Excuses`).
/// Iterates until stable to handle cascading reclassification.
/// Operation: loop + set operations, own calls in closures.
pub(crate) fn apply_leaf_reclassification(results: &mut [FunctionAnalysis]) {
    let (collect, caller_scope) = (Excuses::of, calling_from);
    loop {
        let excuses = collect(results);
        let mut changed = false;
        results.iter_mut().for_each(|fa| {
            let scope = caller_scope(fa);
            if matches!(fa.classification, Classification::Violation { .. })
                && fa.own_calls.iter().all(|call| excuses.excuse(&scope, call))
            {
                fa.classification = Classification::Operation;
                fa.own_calls.clear();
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
