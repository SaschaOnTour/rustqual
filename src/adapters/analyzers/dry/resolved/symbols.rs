//! Reading the symbols rust-analyzer writes.

/// Whether this is a field: `lib/Shape#radius.`, where a constant of a trait,
/// which looks the same, has a name in capital letters. That of an `impl` block
/// is `lib/impl#[Shape]MAX.`
/// Operation: shape of the symbol, no own calls.
pub(super) fn is_field(symbol: &str) -> bool {
    let Some((_, name)) = symbol.trim_end_matches('.').rsplit_once('#') else {
        return false;
    };
    let is_value = symbol.ends_with('.') && !symbol.ends_with(").");
    let starts_small = name.starts_with(['_', '`']);
    let has_small = name.contains(char::is_lowercase) && !name.starts_with('[');
    is_value && (starts_small || has_small)
}

/// `lib/type().` for `lib/r#type().` The `r` of `lib/Handler#run().` stays.
/// Operation: split and join, no own calls.
pub(super) fn without_raw(symbol: &str) -> String {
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
pub(super) const UNRESOLVED: &str = "_";

/// The type a function or a constant belongs to: `Shape` in
/// `lib/impl#[Shape]len().`, in ``lib/impl#[`shapes::Shape<T>`]len().`` and in
/// `lib/Shape#len().`
/// Operation: cut off the name, own call in the closure.
pub(super) fn owner_of(symbol: &str) -> Option<&str> {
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

/// The package in `<scheme> <manager> <package> <version> <path>`.
/// Operation: split and match, no own calls.
pub(super) fn package_of(symbol: &str) -> Option<&str> {
    let parts: Vec<&str> = symbol.split(' ').collect();
    match parts.as_slice() {
        [_, _, package, _, _, ..] => Some(package),
        _ => None,
    }
}

/// The type a symbol is a member of: `lib/Shape#` for `lib/Shape#Circle#`.
/// Operation: cut off the last part, no own calls.
pub(super) fn parent_of(symbol: &str) -> Option<&str> {
    let member = symbol.trim_end_matches(['#', '.']);
    member.rfind('#').map(|end| &symbol[..=end])
}

/// The name of a symbol: `new` for `lib/shape/impl#[Shape]new().`
/// Operation: split, no own calls.
pub(super) fn name_of(symbol: &str) -> Option<&str> {
    let mut names = symbol.rsplit(|c: char| !(c.is_alphanumeric() || c == '_'));
    names.find(|name| !name.is_empty())
}
