//! DRY-007: fields that are filled and never read.
//!
//! The same shape as DRY-002 and DRY-006, one level further in. A field has
//! readers that do not name it: a derive that writes it out, a comparison of its
//! whole type. The former counts as a read; whether the latter takes place only
//! an index can tell.

use std::collections::HashSet;

use super::dead_code::NAMESAKE;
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
    let dead = dead_types.iter().map(|w| (w.file.as_str(), w.line));
    let dead: HashSet<(&str, usize)> = dead.collect();
    let is_judged = |field: &DeclaredField| {
        !field.is_api && !dead.contains(&(field.file.as_str(), field.type_line))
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
        let field = (field.file.as_str(), field.line, field.name.as_str());
        usage.resolved().verdict(field)
    };
    let is_compared = || usage.compared_types().contains(&field.type_name);
    let by_name = || {
        let read = &usage.field_uses().read;
        let name = field.name.trim_start_matches("r#");
        match (read.production.contains(name), read.tests.contains(name)) {
            (true, _) => None,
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
        Verdict::Tests => UnreadFieldKind::TestOnly,
        Verdict::Production => return None,
        Verdict::Unclear => by_name()?,
    };
    match field.implied {
        ImpliedReader::Comparison if verdict == Verdict::Unclear || is_compared() => None,
        ImpliedReader::Comparison => Some((kind, ONLY_COMPARED)),
        _ if by_name().is_none() => Some((kind, NAMESAKE)),
        _ => Some((kind, "")),
    }
}

/// The exemptions that need no marker. A leading underscore says "unused", as
/// it does for rustc.
/// Operation: boolean combination, no own calls.
pub(crate) fn is_excused_unmarked(field: &DeclaredField) -> bool {
    field.is_test
        || field.dead_code_exempt
        || field.implied == ImpliedReader::Always
        || field.name.starts_with('_')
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
        kind,
        suggestion,
        hint,
    }
}
