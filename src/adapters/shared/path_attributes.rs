//! The ways a `mod` names its file, per build: a `#[path = "…"]` (behind a
//! `cfg_attr` or written `r#path` too) or its name.

use super::cfg_test;

/// The builds a way of naming a file is taken in.
#[derive(Clone, Copy, Default)]
pub(crate) struct Builds {
    pub(crate) with_test: bool,
    pub(crate) without_test: bool,
}

impl Builds {
    /// The builds both hold in, if any.
    /// Operation: two conjunctions.
    pub(crate) fn and(self, other: Builds) -> Option<Builds> {
        let both = Builds {
            with_test: self.with_test && other.with_test,
            without_test: self.without_test && other.without_test,
        };
        (both.with_test || both.without_test).then_some(both)
    }
}

/// The ways a `mod` with these attributes names its file, over the builds it
/// may be in: a `#[path = "…"]` (also behind a `cfg_attr`, also `r#path`;
/// the first that certainly applies and every uncertain one before it, as
/// rustc takes the first), or `None` for its name, where no path certainly
/// applies. Once each, with the
/// builds it is taken in.
/// Operation: per build, the paths its attributes apply; own calls in
/// closures.
pub(crate) fn path_attributes(attrs: &[syn::Attribute]) -> Vec<(Option<String>, Builds)> {
    let mut found: Vec<(Option<String>, Builds)> = Vec::new();
    // One no build has still names its file, for what asks about its `cfg`.
    let nowhere = cfg_test::never_present(attrs);
    for test in [true, false] {
        if !nowhere && !cfg_test::may_be_present_in(attrs, test) {
            continue;
        }
        let applied = attrs
            .iter()
            .flat_map(|attr| cfg_test::applied_maybe_in(attr, test));
        let paths = applied.filter_map(|(meta, certain)| path_value(&meta).map(|p| (p, certain)));
        // rustc takes the first `path` a build has (and warns about the
        // rest): each uncertain one may be it, a certain one ends the list.
        let mut paths: Vec<(String, bool)> = paths.collect();
        let first_certain = paths.iter().position(|(_, certain)| *certain);
        paths.truncate(first_certain.map_or(paths.len(), |at| at + 1));
        let named = first_certain.is_none();
        let ways = paths.into_iter().map(|(path, _)| Some(path));
        for way in ways.chain(named.then_some(None)) {
            let at = match found.iter().position(|(known, _)| *known == way) {
                Some(at) => at,
                None => {
                    found.push((way, Builds::default()));
                    found.len() - 1
                }
            };
            let builds = &mut found[at].1;
            match test {
                true => builds.with_test = true,
                false => builds.without_test = true,
            }
        }
    }
    found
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
