//! Whether a name, by the way it is written, can mean a certain symbol.

use super::aliases::Aliases;
use super::forms::{is_type_name, Form};
use super::symbols::{is_field, owner_of, without_raw, UNRESOLVED};

/// Whether a name written like this can mean the symbol.
/// Operation: one question or the other, own calls in closures.
pub(super) fn can_mean(form: &Form, symbol: &str, aliases: &Aliases) -> bool {
    let is_field = |symbol| is_field(symbol);
    let can_mean_item = || can_mean_item(form, symbol, aliases);
    match is_field(symbol) {
        true => matches!(form, Form::Any | Form::Member | Form::Taken),
        false => can_mean_item(),
    }
}

/// Behind a name in small
/// letters stands something free, unless that is another name for a type.
/// Operation: one match, own calls in closures.
fn can_mean_item(form: &Form, symbol: &str, aliases: &Aliases) -> bool {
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
        (Form::Declared | Form::Taken, _) => false,
        (Form::Placeholder, owner) => is_value && owner.is_none(),
        (Form::Free, owner) => owner.is_none(),
        (Form::Around, owner) => owner.is_none() && symbol.ends_with('#'),
        (Form::Member | Form::Called, owner) => owner.is_some(),
        (Form::Of(_), Some(UNRESOLVED)) => true,
        (Form::Of(around), None) => is_module(around) || is_in(around) || may_be(around, None),
        (Form::Of(around), owner) => owner == Some(around) || may_be(around, owner),
    }
}
