//! Which functions a recorded call of the dot graph reaches. A call that
//! sees a function declared in a body reaches that one (`local_calls`);
//! every other call is resolved by its spelling, nearest first, among the
//! functions callable from anywhere.

use std::collections::HashMap;

use crate::domain::analysis_data::FunctionRecord;

/// The functions of the graph, looked up by name and by place.
pub(super) struct Index<'a> {
    functions: &'a [FunctionRecord],
    by_name: HashMap<&'a str, Vec<usize>>,
    by_place: HashMap<(&'a str, usize, usize), usize>,
}

impl<'a> Index<'a> {
    /// Operation: two maps in one pass.
    pub(super) fn of(functions: &'a [FunctionRecord]) -> Self {
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_place = HashMap::new();
        functions.iter().enumerate().for_each(|(i, f)| {
            by_name.entry(f.name.as_str()).or_default().push(i);
            by_place.insert((f.file.as_str(), f.line, f.column), i);
        });
        Self {
            functions,
            by_name,
            by_place,
        }
    }

    /// What every call of `caller` reaches.
    /// Operation: lookups per call, own calls in closures.
    pub(super) fn callees_of(&self, caller: &FunctionRecord) -> Vec<usize> {
        let at = |&(line, column): &(usize, usize)| {
            let place = (caller.file.as_str(), line, column);
            self.by_place.get(&place).copied()
        };
        let local = caller
            .local_calls
            .iter()
            .flat_map(|l| l.places.iter().filter_map(at));
        let spelled = caller.own_calls.iter().flat_map(|callee| {
            let named = self.by_name.get(last_segment(callee));
            let named = named.map_or(&[][..], Vec::as_slice);
            callees(self.functions, named, caller, callee)
        });
        local.chain(spelled).collect()
    }
}

/// The function name a recorded call ends in: `f` of `.f()`, `a::B::f`.
/// Operation: string slicing.
fn last_segment(callee: &str) -> &str {
    let callee = callee.trim_end_matches("()").trim_start_matches('.');
    callee.rsplit("::").next().unwrap_or(callee)
}

/// Where a call written `callee` in `caller` points: the module it names,
/// absolute (`crate::`, `super::` and `self::` read against the caller's
/// module), and the rest of the path, `Self` read as the caller's type.
/// Operation: prefix walk.
fn pointed_at(caller: &FunctionRecord, callee: &str) -> (Vec<String>, Vec<String>) {
    let mut module: Vec<String> = module_of(caller)
        .split("::")
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let mut rest = callee;
    loop {
        if let Some(next) = rest.strip_prefix("crate::") {
            module.clear();
            rest = next;
        } else if let Some(next) = rest.strip_prefix("super::") {
            module.pop();
            rest = next;
        } else if let Some(next) = rest.strip_prefix("self::") {
            rest = next;
        } else {
            break;
        }
    }
    let own_type = caller.parent_type.as_deref().map(type_name);
    let path = rest.split("::").map(|segment| match (segment, own_type) {
        ("Self", Some(own)) => own.to_string(),
        _ => segment.to_string(),
    });
    (module, path.collect())
}

/// What a call written `callee` in `caller` names: the method of a method
/// call, the path with `Self` read as the caller's type, the module and type
/// of a path that ends in a type's function (`m::A::f`), and the qualified
/// name of the free function a path names.
struct Named {
    method: Option<String>,
    through_self: bool,
    spelled: String,
    typed: Option<(String, String)>,
    free: String,
}

impl Named {
    /// Operation: path reading, own call in a closure.
    fn of(caller: &FunctionRecord, callee: &str) -> Self {
        let point = |callee: &str| pointed_at(caller, callee);
        let callee = callee.trim_end_matches("()");
        let method = callee.strip_prefix('.').map(str::to_string);
        let (module, path) = point(callee);
        let typed = match path.as_slice() {
            [front @ .., ty, _] if method.is_none() => {
                let named: Vec<&str> = module.iter().chain(front).map(String::as_str).collect();
                Some((named.join("::"), ty.clone()))
            }
            _ => None,
        };
        let free: Vec<&str> = module.iter().chain(&path).map(String::as_str).collect();
        Self {
            method,
            through_self: callee.starts_with("Self::"),
            spelled: path.join("::"),
            typed,
            free: free.join("::"),
        }
    }
}

/// Which of `named` (the functions of the call's name) `callee` reaches,
/// nearest first: the caller's own impl in its own module (for a method
/// call or `Self::f`), then its type in any impl (for a method call), then
/// the type a path names in the module it names (`A::f`, `m::A::f`), then
/// the free function a path names (`g`, `crate::g`, `super::m::g`), then
/// the caller's file, then all. Within the first of these that is not
/// empty, those in the caller's file, if there are any. A method call
/// (`x.f()`) reaches only what takes `self`; a function declared in a body
/// is reached through `local_calls` alone. A call is recorded without
/// generic arguments (`G::mk` for `G<T>::mk`), and is compared that way.
/// Operation: candidate filtering, own calls in closures.
fn callees(
    functions: &[FunctionRecord],
    named: &[usize],
    caller: &FunctionRecord,
    callee: &str,
) -> Vec<usize> {
    let to = Named::of(caller, callee);
    let method = to.method.as_deref();
    let reached = |f: &FunctionRecord| f.enclosing.is_none() && reaches(f, &to.spelled, method);
    let all: Vec<usize> = named
        .iter()
        .copied()
        .filter(|&i| reached(&functions[i]))
        .collect();
    let nearest = |near: &dyn Fn(&FunctionRecord) -> bool| -> Vec<usize> {
        all.iter()
            .copied()
            .filter(|&i| near(&functions[i]))
            .collect()
    };
    let own_module = |f: &FunctionRecord| module_of(f) == module_of(caller);
    let in_typed = |f: &FunctionRecord, (m, ty): &(String, String)| {
        type_of(f) == Some(ty.as_str()) && module_of(f) == m
    };
    let tiers: &[&dyn Fn(&FunctionRecord) -> bool] = &[
        &|f| {
            (method.is_some() || to.through_self)
                && f.parent_type == caller.parent_type
                && own_module(f)
        },
        &|f| method.is_some() && type_of(f) == type_of(caller),
        &|f| to.typed.as_ref().is_some_and(|typed| in_typed(f, typed)),
        &|f| method.is_none() && f.parent_type.is_none() && f.qualified_name == to.free,
        &|f| f.file == caller.file,
        &|_| true,
    ];
    let mut found = tiers.iter().map(|near| nearest(*near));
    let found = found.find(|t| !t.is_empty()).unwrap_or_default();
    let here: Vec<usize> = found
        .iter()
        .copied()
        .filter(|&i| functions[i].file == caller.file)
        .collect();
    if here.is_empty() {
        found
    } else {
        here
    }
}

/// Whether the call written `path` (or the method call of `method`) can be
/// one of `f`: a method call of a method, a path ending in its type and name
/// for an item of an `impl`, a path ending in its qualified name, or a part
/// of it, for a free function — `g` for `m::g` called inside `m`. What is
/// cut off in front is modules alone: `Ext::connect` reaches no free
/// `connect`, a bare `f` no `A::f`.
/// Operation: string comparisons.
fn reaches(f: &FunctionRecord, path: &str, method: Option<&str>) -> bool {
    let behind_modules = |whole: &str, tail: &str| {
        let front = whole
            .strip_suffix(tail)
            .map(|front| front.strip_suffix("::"));
        whole == tail
            || front.flatten().is_some_and(|front| {
                front
                    .split("::")
                    .all(|s| !s.starts_with(char::is_uppercase))
            })
    };
    match (method, f.parent_type.as_deref()) {
        (Some(name), _) => f.has_receiver && f.name == name,
        (None, Some(parent)) => behind_modules(path, &format!("{}::{}", type_name(parent), f.name)),
        (None, None) => {
            behind_modules(path, &f.qualified_name) || behind_modules(&f.qualified_name, path)
        }
    }
}

/// The inline modules a function is declared in, as its qualified name
/// spells them: `m` for `m::A::run` and for `m::run`.
/// Operation: suffix stripping.
fn module_of(f: &FunctionRecord) -> &str {
    let own = match f.parent_type.as_deref() {
        Some(parent) => format!("{}::{}", parent, f.name),
        None => f.name.clone(),
    };
    let qualified = f.qualified_name.as_str();
    qualified
        .strip_suffix(own.as_str())
        .map_or("", |rest| rest.trim_end_matches("::"))
}

/// The type a function is declared in, without generic arguments.
/// Operation: lookup.
fn type_of(f: &FunctionRecord) -> Option<&str> {
    f.parent_type.as_deref().map(type_name)
}

/// The name of a type without its generic arguments, which only ever
/// follow it: `W<fn () -> u8>` → `W`. Reading the brackets instead would
/// trip over the `>` of `->` and of `{ N > 1 }`.
/// Operation: string slicing.
pub(super) fn type_name(parent: &str) -> &str {
    parent.split('<').next().unwrap_or(parent).trim()
}
