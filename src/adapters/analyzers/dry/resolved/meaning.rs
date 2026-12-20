//! Whether a name, by the way it is written, can mean a certain symbol.

use super::aliases::Aliases;
use super::forms::{is_type_name, Form};

/// Whether a name written like this can mean the symbol. Behind a name in small
/// letters stands something free, unless that is another name for a type.
/// Operation: one match, own calls in closures.
pub(super) fn can_mean(form: &Form, symbol: &str, aliases: &Aliases) -> bool {
    // A type without fields is a value, too.
    let is_value = !symbol.ends_with(").");
    let may_be = |around, owner| aliases.may_stand_for(around, owner);
    let is_module = |name: &str| !is_type_name(name) && !name.starts_with('[');
    let symbol = || without_raw(symbol);
    let symbol = symbol();
    let originals = |around| aliases.originals_of(around).into_iter();
    let is_in = |around| originals(around).any(|name| symbol.contains(&format!("/{name}/")));
    match (form, owner_of(&symbol)) {
        (Form::Any, _) => true,
        (Form::Declared, _) => false,
        (Form::Placeholder, owner) => is_value && owner.is_none(),
        (Form::Free, owner) => owner.is_none(),
        (Form::Around, owner) => owner.is_none() && symbol.ends_with('#'),
        (Form::Member, owner) => owner.is_some(),
        (Form::Of(_), Some(UNRESOLVED)) => true,
        (Form::Of(around), None) => is_module(around) || is_in(around) || may_be(around, None),
        (Form::Of(around), owner) => owner == Some(around) || may_be(around, owner),
    }
}

/// `lib/type().` for `lib/r#type().` The `r` of `lib/Handler#run().` stays.
/// Operation: split and join, no own calls.
fn without_raw(symbol: &str) -> String {
    let mut parts = symbol.split("r#");
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        if plain.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            plain.push_str("r#");
        }
        plain.push_str(part);
    }
    plain
}

/// The type of an `impl` block rust-analyzer cannot tell, such as one a macro
/// declares: `impl#[_]new().`
const UNRESOLVED: &str = "_";

/// The type a function or a constant belongs to: `Shape` in
/// `lib/impl#[Shape]len().`, in ``lib/impl#[`shapes::Shape<T>`]len().`` and in
/// `lib/Shape#len().`
/// Operation: cut off the name, own call in the closure.
fn owner_of(symbol: &str) -> Option<&str> {
    let type_name = |ty| last_name(ty);
    let member = symbol.trim_end_matches(['#', '.', '(', ')', '`']);
    let around = &member[..member.rfind(['#', ']', '/'])? + 1];
    if around.ends_with('/') {
        return None;
    }
    let Some((_, ty)) = around.split_once("impl#[") else {
        return around.rsplit('/').next().map(type_name);
    };
    let ty = match ty.strip_prefix('`') {
        Some(quoted) => quoted.split('`').next(),
        None => ty.split(']').next(),
    };
    // `<T as Trait>::Out` cannot be told.
    ty.map(|ty| match ty.starts_with('<') {
        true => UNRESOLVED,
        false => type_name(ty),
    })
}

/// `Shape` in `&'a shapes::Shape<T>`, in `[Shape]` and in `Shape#Circle#`.
/// Operation: cut on both sides, no own calls.
fn last_name(ty: &str) -> &str {
    let is_of_name = |c: char| c.is_alphanumeric() || c == '_';
    let path = ty.split(['<', '#', '+', ';', ',']).next().unwrap_or(ty);
    let path = path.trim_end_matches(|c| !is_of_name(c));
    path.rsplit(|c| !is_of_name(c)).next().unwrap_or(path)
}
