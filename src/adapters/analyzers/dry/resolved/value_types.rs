//! The types of the values production compares, as the index prints them.

use std::collections::HashMap;

use super::contexts::Place;
use super::symbols::{name_of, owner_of};
use crate::adapters::analyzers::dry::comparisons::Operand;

/// What the index knows about a name: its symbol, and what it prints about it.
pub(super) type Known<'a> = (Option<&'a str>, Option<&'a str>);

/// The names in the type of each value, given what is known about each place.
/// With several indexes that may be more than one thing.
/// Operation: worklist, own calls in closures.
pub(super) fn type_names<'a>(
    compared: impl Iterator<Item = &'a Operand>,
    known: &HashMap<Place, Vec<Known<'_>>>,
) -> Vec<String> {
    let owner = |symbol| owner_of(symbol);
    let name = |symbol| name_of(symbol);
    let in_type = |printed| names_in_type(printed);
    let meanings = |value: &'a Operand| {
        let known = known.get(&value.place).map(Vec::as_slice);
        let known = known.unwrap_or(&[(None, None)]).iter();
        known.map(move |known| (value, *known))
    };
    let mut open: Vec<(&Operand, Known<'_>)> = compared.flat_map(meanings).collect();
    let mut found = Vec::new();
    while let Some((value, (symbol, printed))) = open.pop() {
        let of_type = symbol.filter(|symbol| symbol.ends_with('#'));
        let names = printed.filter(|_| of_type.is_none()).map(in_type);
        let is_generic = names
            .as_ref()
            .is_some_and(|names| names.iter().any(is_parameter));
        if is_generic || (names.is_none() && value.keeps_type) {
            open.extend(value.from.iter().flat_map(meanings));
        }
        let of_self = symbol.filter(|_| is_generic).and_then(owner);
        // A struct literal, or a variant.
        let types = of_type.into_iter().flat_map(|s| [name(s), owner(s)]);
        let types = types.flatten().chain(of_self).map(str::to_string);
        found.extend(types.chain(names.unwrap_or_default()));
    }
    found
}

/// `Self`, `T` or `K2`: the type depends on what the function is called on.
/// Operation: shape of the name, no own calls.
fn is_parameter(name: &String) -> bool {
    let is_short = name.len() <= 2 && !name.contains(|c: char| c.is_lowercase());
    name == "Self" || is_short
}

/// The names in the type of `let key: &[Shape]`, or in what `fn get() -> Shape`
/// returns.
/// Operation: cut and split, no own calls.
fn names_in_type(printed: &str) -> Vec<String> {
    let ty = match printed.contains("fn ") {
        true => printed.rsplit_once("->").map(|(_, ty)| ty),
        false => printed.split_once(':').map(|(_, ty)| ty),
    };
    let words = ty.unwrap_or_default();
    let words = words.split(|c: char| !(c.is_alphanumeric() || c == '_'));
    let types = words.filter(|word| word.starts_with(|c: char| c.is_uppercase()));
    types.map(str::to_string).collect()
}
