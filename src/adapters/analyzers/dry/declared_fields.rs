//! The named fields DRY-007 judges.

use std::collections::{HashMap, HashSet};

use quote::ToTokens;

use super::implied_readers::implied_reader;
use crate::adapters::shared::cfg_test::has_cfg_test;
use crate::adapters::shared::declared_field::{DeclaredField, ImpliedReader};
use crate::adapters::shared::macro_tokens::all_idents;

/// A type and where it stands.
pub(crate) struct OwnerType<'a> {
    pub(crate) file: &'a str,
    pub(crate) ident: &'a syn::Ident,
    pub(crate) attrs: &'a [syn::Attribute],
    pub(crate) is_test: bool,
}

#[derive(Default)]
pub(crate) struct DeclaredFields {
    pub(crate) fields: Vec<DeclaredField>,
    /// The names in the fields of each type, those without a name included, and
    /// what each `type A = …` and `use … as A` stands for.
    pub(crate) contents: HashMap<String, HashSet<String>>,
    /// The structs without fields.
    pub(crate) units: HashSet<String>,
    /// The structs and enums with any.
    full: HashSet<String>,
}

impl DeclaredFields {
    /// Take in the fields of a struct, or those of a `variant`. `is_exempt` says
    /// whether the attributes of a field excuse it.
    /// Operation: one pass over the fields, own calls in closures.
    pub(crate) fn add(
        &mut self,
        ty: &OwnerType<'_>,
        variant: Option<&syn::Variant>,
        fields: &syn::Fields,
        is_exempt: impl Fn(&[syn::Attribute]) -> bool,
    ) {
        let of_variant = variant.map_or(&[][..], |v| v.attrs.as_slice());
        let around = [ty.attrs, of_variant].concat();
        let implied = |name: &syn::Ident, field| implied_reader(&around, name, field);
        let names = |ty: &syn::Type| all_idents(&ty.to_token_stream()).collect::<Vec<_>>();
        let has_cfg_test = |attrs: &[syn::Attribute]| has_cfg_test(attrs);
        let is_test = ty.is_test || has_cfg_test(of_variant);
        let named_type = |ty: &syn::Type| named_type(ty);
        let type_name = ty.ident.to_string();
        let owner = match variant {
            Some(variant) => format!("{type_name}::{}", variant.ident),
            None => type_name.clone(),
        };
        let is_unit = variant.is_none() && matches!(fields, syn::Fields::Unit);
        let same_kind = match is_unit {
            true => &mut self.units,
            false => &mut self.full,
        };
        same_kind.insert(type_name.clone());
        let contents = self.contents.entry(type_name.clone()).or_default();
        for field in fields {
            contents.extend(names(&field.ty));
            let Some(name) = &field.ident else { continue };
            self.fields.push(DeclaredField {
                name: name.to_string(),
                owner: owner.clone(),
                type_name: type_name.clone(),
                type_line: ty.ident.span().start().line,
                type_column: ty.ident.span().start().column,
                file: ty.file.to_string(),
                line: name.span().start().line,
                column: name.span().start().column,
                is_test: is_test || has_cfg_test(&field.attrs),
                dead_code_exempt: is_exempt(&field.attrs),
                implied: implied(name, field),
                of_type: named_type(&field.ty),
                is_public: variant.is_some() || matches!(field.vis, syn::Visibility::Public(_)),
                is_api: false,
                is_test_helper: false,
            });
        }
    }

    /// Operation: insert, no own calls.
    pub(crate) fn add_alias(&mut self, alias: &syn::ItemType) {
        let names = all_idents(&alias.ty.to_token_stream());
        let contents = self.contents.entry(alias.ident.to_string()).or_default();
        contents.extend(names);
    }

    /// Operation: one insert per new name, no own calls.
    pub(crate) fn add_renames(&mut self, renames: Vec<(String, String)>) {
        for (alias, original) in renames {
            self.contents.entry(alias).or_default().insert(original);
        }
    }

    /// A field of a type without fields holds nothing to read, as with
    /// `PhantomData`. It stands for something, often that nobody else can build
    /// its struct. If another type has the same name, nobody knows which one this is.
    /// Operation: filter + update, no own calls.
    pub(crate) fn excuse_units(&mut self) {
        let units: HashSet<&String> = self.units.difference(&self.full).collect();
        let of_units = |field: &&mut DeclaredField| {
            let ty = field.of_type.as_ref();
            ty.is_some_and(|ty| units.contains(ty))
        };
        let excused = self.fields.iter_mut().filter(of_units);
        excused.for_each(|field| field.implied = ImpliedReader::Always);
    }
}

/// The last name of a type written as a path without arguments.
/// Operation: shape match, no own calls.
fn named_type(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(ty) = ty else { return None };
    let last = ty.path.segments.last()?;
    last.arguments.is_empty().then(|| last.ident.to_string())
}
