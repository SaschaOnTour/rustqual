//! Which function a call in the `dot` graph reaches. A call names its
//! callee only, so it is resolved by name, nearest first.

use crate::adapters::analyzers::iosp::visitor::call_names::without_type_arguments;
use crate::domain::analysis_data::FunctionRecord;

/// The function name a recorded call ends in: `f` of `.f()`, `a::B::f`.
pub(super) fn last_segment(callee: &str) -> &str {
    let callee = callee.trim_end_matches("()").trim_start_matches('.');
    callee.rsplit("::").next().unwrap_or(callee)
}

/// Which of `named` (the functions of the call's name) `callee` reaches,
/// nearest first: the caller's own impl (for a method call, `Self::f` or a
/// call through the caller's type), then its type in any impl (for a method
/// call), then the caller's file, then all. Within the first of these that
/// is not empty, those in the caller's file, if there are any: two types of
/// one name in two modules are not one type. What the call can mean at all
/// is `reached`'s answer.
/// Operation: candidate filtering.
pub(super) fn callees(
    functions: &[FunctionRecord],
    named: &[usize],
    caller: &FunctionRecord,
    callee: &str,
) -> Vec<usize> {
    let callee = callee.trim_end_matches("()");
    let own_type = caller.parent_type.as_deref().map(type_name);
    let (callee, through_self) = match (callee.strip_prefix("Self::"), own_type) {
        (Some(rest), Some(own)) => (format!("{own}::{rest}"), true),
        _ => (callee.to_string(), false),
    };
    let method = callee.strip_prefix('.');
    let through_own_type = through_self
        || own_type.is_some_and(|own| {
            callee
                .strip_prefix(own)
                .is_some_and(|rest| rest.starts_with("::"))
        });
    let all = reached(functions, named, &callee);
    let nearest = |near: &dyn Fn(&FunctionRecord) -> bool| -> Vec<usize> {
        all.iter()
            .copied()
            .filter(|&i| near(&functions[i]))
            .collect()
    };
    fn type_of(f: &FunctionRecord) -> Option<&str> {
        f.parent_type.as_deref().map(type_name)
    }
    let own_impl =
        nearest(&|f| (method.is_some() || through_own_type) && f.parent_type == caller.parent_type);
    let same_type = nearest(&|f| method.is_some() && type_of(f) == type_of(caller));
    let same_file = nearest(&|f| f.file == caller.file);
    let found = [own_impl, same_type, same_file, all.clone()]
        .into_iter()
        .find(|found| !found.is_empty())
        .unwrap_or_default();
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

/// Which of `named` the call `callee` (`Self::` resolved) can mean: a
/// method call (`.f`) what takes `self`; a call naming its type's arguments
/// (`G<u16>::f`) the function of exactly that name if there is one, else,
/// like a call without them, every `G::f` (`impl<T> G<T>` among them).
/// Operation: filtering by name.
fn reached(functions: &[FunctionRecord], named: &[usize], callee: &str) -> Vec<usize> {
    let method = callee.strip_prefix('.');
    let loose = without_type_arguments(callee);
    let means = |f: &FunctionRecord, exactly: bool| match method {
        Some(name) => f.has_receiver && f.name == name,
        None if exactly => f.qualified_name == callee,
        None => match f.parent_type.as_deref() {
            Some(parent) => format!("{}::{}", type_name(parent), f.name) == loose,
            None => f.qualified_name == loose,
        },
    };
    let meaning = |exactly: bool| -> Vec<usize> {
        named
            .iter()
            .copied()
            .filter(|&i| means(&functions[i], exactly))
            .collect()
    };
    let exact = meaning(true);
    match exact.is_empty() {
        true => meaning(false),
        false => exact,
    }
}

/// The name of a type without its generic arguments, which only ever
/// follow it: `W<fn () -> u8>` → `W`. Reading the brackets instead would
/// trip over the `>` of `->` and of `{ N > 1 }`.
fn type_name(parent: &str) -> &str {
    parent.split('<').next().unwrap_or(parent).trim()
}
