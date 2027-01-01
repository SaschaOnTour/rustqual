//! The `dead_code` lint level, as the builds it is `allow` in.
//!
//! Rust lint levels are inherited innermost-first and cross file boundaries:
//! `#![allow(dead_code)]` on a module covers its child files too, an inner
//! `deny` revokes an outer `allow`, and `forbid` is kept by everything
//! inside (rustc rejects an `allow` under it). A `cfg_attr` sets a level in
//! some builds only, so a level is two conditions over the builds: where it
//! is `allow` (`allow` and `expect`) and where it is `forbid`. A declaration
//! is excused where no build it is in leaves `dead_code` reported.

use syn::ext::IdentExt;

use super::cfg_formula::Formula;
use super::cfg_test::applied_under;

/// The builds the level is `allow` in, and those it is `forbid` in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Levels {
    allow: Formula,
    forbid: Formula,
}

impl Levels {
    /// Reported in every build: what nothing excuses.
    pub(crate) const REPORT: Self = Self {
        allow: Formula::False,
        forbid: Formula::False,
    };

    /// The level a package's `[lints]` gives `dead_code` in every build of
    /// its targets: `allow`/`expect`, `forbid`, or one that reports.
    /// Operation: lookup.
    pub(crate) fn of_manifest(level: &str) -> Self {
        match level {
            "allow" | "expect" => Self {
                allow: Formula::True,
                forbid: Formula::False,
            },
            "forbid" => Self {
                allow: Formula::False,
                forbid: Formula::True,
            },
            _ => Self::REPORT,
        }
    }

    /// The level `attrs` set under this one, folded in source order as
    /// rustc does (`#[deny] #[allow]` is allowed), each `cfg_attr` in the
    /// builds it holds in; where it is `forbid`, nothing relaxes it.
    /// Operation: fold over the applied lint metas.
    pub(crate) fn under(&self, attrs: &[syn::Attribute]) -> Self {
        let applied = attrs.iter().flat_map(applied_under);
        let levels = applied.filter_map(|(meta, when)| meta_level(&meta).map(|l| (l, when)));
        let start = Self {
            allow: self.allow.clone(),
            forbid: self.forbid.clone(),
        };
        levels.fold(start, |found, (level, when)| match level {
            Level::Allow => Self {
                allow: found.allow.or(when.and(found.forbid.clone().not())),
                forbid: found.forbid,
            },
            Level::Report => Self {
                allow: found.allow.and(when.not()),
                forbid: found.forbid,
            },
            Level::Forbid => Self {
                allow: found.allow.and(when.clone().not()),
                forbid: found.forbid.or(when),
            },
        })
    }

    /// Whether a declaration that is there in the builds `present` is
    /// excused: no build it is in reports `dead_code`.
    /// Operation: one question.
    pub(crate) fn excuses(&self, present: &Formula) -> bool {
        present.clone().and(self.allow.clone().not()).never_holds()
    }

    /// This level for something that is there in the builds `present`,
    /// made to hold wherever it is not, so it can be joined with the level
    /// of another mount without its presence.
    /// Operation: two conditions.
    pub(crate) fn within(&self, present: &Formula) -> Self {
        Self {
            allow: present.clone().not().or(self.allow.clone()),
            forbid: present.clone().and(self.forbid.clone()),
        }
    }

    /// The level of two mounts of one thing, each `within` its builds:
    /// allowed only where both allow, as rustc reports in the module that
    /// does not; forbidden where either forbids.
    /// Operation: two conditions.
    pub(crate) fn both(&self, other: &Levels) -> Self {
        Self {
            allow: self.allow.clone().and(other.allow.clone()),
            forbid: self.forbid.clone().or(other.forbid.clone()),
        }
    }

    /// Whether every build where this holds `other` holds too, for both
    /// conditions: a level that changed nothing.
    /// Operation: two questions.
    pub(crate) fn same_as(&self, other: &Levels) -> bool {
        let same = |a: &Formula, b: &Formula| {
            let apart = a
                .clone()
                .and(b.clone().not())
                .or(b.clone().and(a.clone().not()));
            apart.never_holds()
        };
        same(&self.allow, &other.allow) && same(&self.forbid, &other.forbid)
    }
}

/// What one lint attribute says about `dead_code`.
enum Level {
    Allow,
    Report,
    Forbid,
}

/// The level one attribute sets for `dead_code`, or `None` when it is not a
/// lint attribute or names a different lint. `warn` and `deny` both report;
/// `expect` is allowed. Raw names are their plain ones.
/// Operation: path lookup + lint-list check, own call in the guard.
fn meta_level(meta: &syn::Meta) -> Option<Level> {
    let name = meta.path().get_ident().map(|i| i.unraw().to_string());
    let level = match name.as_deref()? {
        "allow" | "expect" => Level::Allow,
        "forbid" => Level::Forbid,
        "warn" | "deny" => Level::Report,
        _ => return None,
    };
    names_dead_code(meta).then_some(level)
}

/// True if this lint attribute names `dead_code`, or `unused`, the group it is
/// in. A `reason = "…"` may follow.
/// Operation: punctuated parse + any-match, no own calls.
fn names_dead_code(meta: &syn::Meta) -> bool {
    let syn::Meta::List(list) = meta else {
        return false;
    };
    let lints = list.parse_args_with(
        syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
    );
    lints.is_ok_and(|lints| {
        let name = |p: &syn::Path| p.get_ident().map(|i| i.unraw().to_string());
        let mut lints = lints.iter().map(syn::Meta::path).filter_map(name);
        lints.any(|lint| lint == "dead_code" || lint == "unused")
    })
}
