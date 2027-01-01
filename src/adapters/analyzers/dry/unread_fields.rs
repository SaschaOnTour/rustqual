//! DRY-007: fields that are filled and never read.
//!
//! The same shape as DRY-002 and DRY-006, one level further in. A field has
//! readers that do not name it: a derive that writes it out, a comparison of its
//! whole type. The former counts as a read; whether the latter takes place only
//! an index can tell.

use std::collections::{HashMap, HashSet};

use super::dead_code::namesake;
use super::dead_types::DeadTypeWarning;
use super::resolved::Verdict;
use super::usage::Usage;
use crate::adapters::shared::declared_field::{DeclaredField, ImpliedReader};

/// Why a field is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadFieldKind {
    /// Nothing reads it.
    Unread,
    /// Only test code reads it.
    TestOnly,
}

/// A warning about a field production does not read.
#[derive(Debug, Clone)]
pub struct UnreadFieldWarning {
    /// `Shape.radius`, or `Shape::Circle.radius`.
    pub name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the field's name.
    pub column: usize,
    pub kind: UnreadFieldKind,
    pub suggestion: String,
    /// What to check first, also part of `suggestion`. Empty if nothing.
    pub hint: &'static str,
}

/// Why nothing in production seems to read a field, and what to add to that.
pub(crate) type Unread = (UnreadFieldKind, &'static str);

/// The fields production does not read, but for those of a type that is
/// reported as a whole, in `dead_types`.
/// Operation: filter and project, own calls in closures.
/// Note: the `detect_unread_fields` config flag is checked by the pipeline caller.
pub(crate) fn detect_unread_fields(
    usage: &Usage<'_>,
    dead_types: &[DeadTypeWarning],
) -> Vec<UnreadFieldWarning> {
    let dead = dead_types
        .iter()
        .map(|w| (w.file.as_str(), w.line, w.column));
    let dead: HashSet<(&str, usize, usize)> = dead.collect();
    let is_judged = |field: &DeclaredField| {
        let of_type = (field.file.as_str(), field.type_line, field.type_column);
        let excused = field.is_api && !field.is_test;
        !excused && !dead.contains(&of_type)
    };
    let fields = || usage.fields();
    let unread = |field| unread(usage, field);
    let warning = |field, unread| warning(field, unread);
    let judged = fields().iter().filter(|field| is_judged(field));
    let found = judged.filter_map(|field| Some((field, unread(field)?)));
    let is_excused = |(field, (kind, _)): &(&DeclaredField, Unread)| {
        field.is_test_helper && *kind == UnreadFieldKind::TestOnly
    };
    let found = found.filter(|found| !is_excused(found));
    found
        .map(|(field, unread)| warning(field, unread))
        .collect()
}

/// Added to the finding where nothing but a derived `PartialEq` reads a field.
const ONLY_COMPARED: &str = " (its type can be compared, but production was \
     not seen to do so; check generic code that gets one)";

/// Whether production leaves the field unread, whatever the markers say.
/// Operation: verdict dispatch, own calls in closures.
pub(crate) fn unread(usage: &Usage<'_>, field: &DeclaredField) -> Option<Unread> {
    let verdict = || {
        let field = (
            field.file.as_str(),
            (field.line, field.column),
            field.name.as_str(),
        );
        usage.resolved().verdict(field)
    };
    let compared = || usage.compared_types();
    let by_name = || {
        let read = &usage.field_uses().read;
        let name = field.plain_name();
        match (read.production.contains(name), read.tests.contains(name)) {
            (true, _) => None,
            // Read by tests is what a field of test code is for.
            (false, true) if field.is_test => None,
            (false, true) => Some(UnreadFieldKind::TestOnly),
            (false, false) => Some(UnreadFieldKind::Unread),
        }
    };
    if is_excused_unmarked(field) {
        return None;
    }
    let verdict = verdict();
    let kind = match verdict {
        Verdict::Nobody => UnreadFieldKind::Unread,
        // Read by tests is what a field of test code is for.
        Verdict::Tests if field.is_test => return None,
        Verdict::Tests => UnreadFieldKind::TestOnly,
        Verdict::Production => return None,
        Verdict::Unclear => by_name()?,
    };
    match field.implied {
        ImpliedReader::Comparison if verdict == Verdict::Unclear => None,
        ImpliedReader::Comparison => {
            let compared = compared();
            let by_tests = compared.tests.contains(&field.type_name);
            let kind = match by_tests {
                true => UnreadFieldKind::TestOnly,
                false => kind,
            };
            // Tests compare through macros and generic helpers the syntax does
            // not see, so in test code the derive reads, as it does for rustc.
            let is_read = compared.production.contains(&field.type_name) || field.is_test;
            (!is_read).then_some((kind, ONLY_COMPARED))
        }
        _ if by_name().is_none() => {
            let by = match kind {
                UnreadFieldKind::TestOnly => Verdict::Tests,
                UnreadFieldKind::Unread => Verdict::Nobody,
            };
            Some((kind, namesake(by)))
        }
        _ => Some((kind, "")),
    }
}

/// Who reads the field, as far as that is certain. Without an index a derived
/// `PartialEq` may, and so may whoever reads another field of the name. That is
/// enough to report nothing, but not to call a marker needless. `names` are those
/// of one field only; that a type of another crate has one, too, is not seen.
/// Operation: verdict dispatch, own calls in closures.
pub(crate) fn certain_readers(
    usage: &Usage<'_>,
    names: &HashSet<&str>,
    field: &DeclaredField,
) -> Verdict {
    let unread = || unread(usage, field);
    let verdict = || {
        let field = (
            field.file.as_str(),
            (field.line, field.column),
            field.name.as_str(),
        );
        usage.resolved().verdict(field)
    };
    let resolved = || usage.resolved();
    let is_read_by_name = || {
        let name = field.plain_name();
        let has_index = resolved().fitting > 0;
        !has_index && names.contains(name) && usage.field_uses().read.production.contains(name)
    };
    match (unread(), verdict()) {
        (Some((UnreadFieldKind::Unread, _)), _) => Verdict::Nobody,
        (Some((UnreadFieldKind::TestOnly, _)), _) => Verdict::Tests,
        (None, Verdict::Unclear) if !is_read_by_name() => Verdict::Unclear,
        (None, _) => Verdict::Production,
    }
}

/// The names only one field has.
/// Operation: frequency count, own call in the closure.
pub(crate) fn unique_names(fields: &[DeclaredField]) -> HashSet<&str> {
    let mut times: HashMap<&str, usize> = HashMap::new();
    let names = fields.iter().map(|field| field.plain_name());
    names.for_each(|name| *times.entry(name).or_default() += 1);
    let once = times.into_iter().filter(|(_, times)| *times == 1);
    once.map(|(name, _)| name).collect()
}

/// The exemptions that need no marker. A leading underscore says "unused", as
/// it does for rustc.
/// Operation: boolean combination, no own calls.
pub(crate) fn is_excused_unmarked(field: &DeclaredField) -> bool {
    field.dead_code_exempt
        || field.implied == ImpliedReader::Always
        || field.plain_name().starts_with('_')
}

/// Operation: struct construction, own call in the closure.
fn warning(field: &DeclaredField, (kind, hint): Unread) -> UnreadFieldWarning {
    let name = || field.qualified_name();
    let suggestion = match kind {
        UnreadFieldKind::Unread => {
            format!("filled, but never read{hint}; remove it, or give it the effect it was meant to have")
        }
        UnreadFieldKind::TestOnly => format!(
            "only read in test code{hint}; remove it, or annotate it with // qual:api if \
             code outside reads it, // qual:test_helper if it serves the tests"
        ),
    };
    UnreadFieldWarning {
        name: name(),
        file: field.file.clone(),
        line: field.line,
        column: field.column,
        kind,
        suggestion,
        hint,
    }
}
