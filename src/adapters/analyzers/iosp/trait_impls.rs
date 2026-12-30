//! The trait `impl` blocks the workspace writes, by the names of their type
//! and trait: an empty `impl T for S {}` holds no function, yet it makes
//! `T`'s default methods those of `S`.

use std::collections::HashSet;

use syn::ext::IdentExt;
use syn::visit::Visit;

/// (type name, trait name) of every trait `impl` written out in source,
/// raw names unrawed, paths and arguments left out (`S`, `T` of `impl
/// m::T<u8> for crate::S<u16>`). A macro's `impl` is not among them.
pub type TraitImpls = HashSet<(String, String)>;

/// Collect the trait `impl`s of every parsed file, those in bodies and
/// inline modules included.
/// Operation: one walk over every file.
pub(crate) fn trait_impls(parsed: &[(String, String, syn::File)]) -> TraitImpls {
    let mut collector = Collector::default();
    parsed
        .iter()
        .for_each(|(_, _, file)| collector.visit_file(file));
    collector.found
}

#[derive(Default)]
struct Collector {
    found: TraitImpls,
}

impl<'ast> Visit<'ast> for Collector {
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let last = |path: &syn::Path| path.segments.last().map(|s| s.ident.unraw().to_string());
        let own = match &*item.self_ty {
            syn::Type::Path(p) if p.qself.is_none() => last(&p.path),
            _ => None,
        };
        let of_trait = item.trait_.as_ref().and_then(|(_, path, _)| last(path));
        if let (Some(own), Some(of_trait)) = (own, of_trait) {
            self.found.insert((own, of_trait));
        }
        syn::visit::visit_item_impl(self, item);
    }
}
