//! What a call reaches among the functions declared in the bodies and
//! modules around it: the innermost declaration that hides, a value bound
//! nearer, an import that may bring the name in.

use super::import_paths::is_workspace_glob;
use super::local_items::{Kind, LocalFn};
use crate::domain::analysis_data::LocalCall;

/// What one scope says of a call, looked at from inside.
enum Step {
    /// A value bound there, or an import that may bring the name in: no
    /// function declared in a body.
    Elsewhere,
    /// An `extern` function declared there: nothing analysed.
    Foreign,
    /// The functions declared there that hide every other of the name.
    Hiding(Vec<(usize, usize)>),
    /// Nothing of the name: the next scope out decides.
    Further,
}

/// What `scope` says of the call `spelled` (a method call if `method`).
/// Operation: scans of the scope.
fn step_in(scope: &[LocalFn], spelled: &str, method: bool) -> Step {
    let head = spelled.split("::").next().unwrap_or(spelled);
    let named = |kind: &Kind| {
        scope
            .iter()
            .any(|f| f.kind == *kind && f.spelling == spelled)
    };
    // A glob from the workspace may bring in the name; one from the standard
    // library or of a type's items (`use Kind::*`) brings in no function of
    // the workspace.
    let imports = |f: &LocalFn| match &f.kind {
        Kind::Import { .. } => f.spelling == head,
        Kind::Glob { .. } => is_workspace_glob(f),
        Kind::Function { .. } | Kind::Module | Kind::Foreign | Kind::Value => false,
    };
    let hiding: Vec<(usize, usize)> = scope
        .iter()
        .filter_map(|f| match f.kind {
            Kind::Function { place, hides: true } if f.spelling == spelled => Some(place),
            _ => None,
        })
        .collect();
    match () {
        _ if named(&Kind::Value) => Step::Elsewhere,
        _ if named(&Kind::Foreign) => Step::Foreign,
        _ if !hiding.is_empty() => Step::Hiding(hiding),
        _ if !method && scope.iter().any(imports) => Step::Elsewhere,
        _ => Step::Further,
    }
}

/// What the call `spelled` reaches among the functions `visible` declares
/// (outermost scope first): the innermost declaration that hides, or else
/// every method of that name. `None` where it sees none, or where an import
/// nearer than any such function may bring the name in. An `extern`
/// function declared nearer is reached with no place: nothing analysed.
/// Operation: a step per scope from the innermost, own call.
pub(crate) fn target_of(visible: &[Vec<LocalFn>], spelled: &str) -> Option<LocalCall> {
    let method = spelled.starts_with('.');
    let mut hiding = None;
    let mut foreign = false;
    for scope in visible.iter().rev() {
        match step_in(scope, spelled, method) {
            Step::Elsewhere => return None,
            Step::Foreign => {
                foreign = true;
                hiding = Some(Vec::new());
                break;
            }
            Step::Hiding(places) => {
                hiding = Some(places);
                break;
            }
            Step::Further => {}
        }
    }
    let methods = || -> Vec<(usize, usize)> {
        let all = visible.iter().flatten().filter(|f| f.spelling == spelled);
        let places = all.filter_map(|f| match f.kind {
            Kind::Function { place, .. } => Some(place),
            _ => None,
        });
        places.collect()
    };
    let (places, only) = match hiding {
        Some(places) => (places, true),
        None => (methods(), false),
    };
    (foreign || !places.is_empty()).then(|| LocalCall {
        name: spelled.to_string(),
        places,
        only,
    })
}
