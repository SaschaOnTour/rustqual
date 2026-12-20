//! The names that stand somewhere the index does not explain, and what they may
//! mean there.

use std::collections::{HashMap, HashSet};

use super::aliases::Aliases;
use super::forms::Form;
use super::meaning::can_mean;

/// Names, and how they are written.
pub(super) type Written = HashMap<String, HashSet<Form>>;

/// Names with a place the index says nothing about.
pub(super) struct Unexplained<'n> {
    pub(super) in_production: Written,
    pub(super) in_tests: Written,
    pub(super) aliases: &'n Aliases,
}

impl Unexplained<'_> {
    /// Whether one of the open places can mean the symbol, by its name, another
    /// one a `use` gives it, or that of an imported variant. Nothing is a member
    /// of a variant, and behind a module stands only one that a `pub use` exports.
    /// Operation: two searches, own calls in closures.
    pub(super) fn may_name(&self, places: &Written, symbol: &str, name: &str) -> bool {
        let fits = |form: &Form| can_mean(form, symbol, self.aliases);
        let names = || self.aliases.names_for(&HashSet::from([name]));
        let names = names();
        let variants = |exported| self.aliases.variants_of(&names, exported);
        let written = |name: &&str| places.get(*name).into_iter().flatten();
        let is_variant = |name: &&str, form: &Form| match form {
            Form::Around => false,
            Form::Of(_) => variants(true).contains(name),
            _ => true,
        };
        let mut of_variants = variants(false)
            .into_iter()
            .filter(|_| symbol.ends_with('#'));
        names.iter().flat_map(written).any(fits)
            || of_variants.any(|name| written(&name).any(|f| is_variant(&name, f) && fits(f)))
    }
}
