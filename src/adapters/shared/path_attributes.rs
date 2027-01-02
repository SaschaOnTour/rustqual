//! The ways a `mod` names its file, per build: a `#[path = "…"]` (behind a
//! `cfg_attr` or written `r#path` too) or its name.

use super::cfg_formula::Formula;
use super::cfg_test;

/// The ways a `mod` with these attributes names its file, each with the
/// builds it is taken in: a `#[path = "…"]` (also behind a `cfg_attr`, also
/// `r#path`) where it is the first that applies, as rustc takes the first,
/// or `None` for its name, where none applies. Every way some build would
/// take if the `mod` were there, so one no build has still names its file,
/// in no build.
/// Operation: fold over the paths in order, own calls in closures.
pub(crate) fn path_attributes(attrs: &[syn::Attribute]) -> Vec<(Option<String>, Formula)> {
    let applied = attrs.iter().flat_map(cfg_test::applied_under);
    let paths = applied.filter_map(|(meta, when)| path_value(&meta).map(|p| (p, when)));
    let mut found: Vec<(Option<String>, Formula)> = Vec::new();
    let mut earlier = Formula::False;
    for (path, when) in paths {
        let taken = when.clone().and(earlier.clone().not());
        earlier = earlier.or(when);
        found.push((Some(path), taken));
    }
    found.push((None, earlier.not()));
    let mut ways: Vec<(Option<String>, Formula)> = Vec::new();
    for (way, taken) in found.into_iter().filter(|(_, taken)| taken.can_hold()) {
        match ways.iter_mut().find(|(known, _)| *known == way) {
            Some((_, builds)) => *builds = std::mem::replace(builds, Formula::False).or(taken),
            None => ways.push((way, taken)),
        }
    }
    let present = cfg_test::present(attrs);
    let within = |(way, taken): (Option<String>, Formula)| (way, present.clone().and(taken));
    ways.into_iter().map(within).collect()
}

/// The file a `path = "…"` meta gives, a raw `r#path` too.
/// Operation: pattern match, no own calls.
fn path_value(meta: &syn::Meta) -> Option<String> {
    let syn::Meta::NameValue(nv) = meta else {
        return None;
    };
    let name = nv
        .path
        .get_ident()
        .map(|i| syn::ext::IdentExt::unraw(i).to_string());
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(path),
        ..
    }) = &nv.value
    else {
        return None;
    };
    (name.as_deref() == Some("path")).then(|| path.value())
}
