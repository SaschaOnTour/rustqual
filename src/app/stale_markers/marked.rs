//! The declarations a bare marker can stand on, and whether production uses
//! them.

use std::collections::{HashMap, HashSet};

use super::MarkerContext;
use crate::adapters::analyzers::dry::resolved::{Declaration, Verdict};
use crate::adapters::analyzers::dry::unread_fields::is_excused_unmarked;
use crate::adapters::shared::declared_field::DeclaredField;
use crate::adapters::shared::declared_type::DeclaredType;
use crate::domain::findings::MarkerKind;

/// One marked declaration, whatever kind. The check asks a function and a type
/// the same three questions — is it exempt anyway, can it be named from
/// outside, does production use it — so they are answered against one shape.
pub(super) struct Marked<'a> {
    pub(super) file: &'a str,
    pub(super) line: usize,
    /// The 0-based column of the name: another item may share the line.
    pub(super) column: usize,
    /// The name external reachability is keyed by.
    pub(super) name: &'a str,
    /// Whether it is visible itself: a field may be private in a public type. For
    /// the rest `name` says it all.
    pub(super) is_public: bool,
    /// The name shown in the message (qualified, for a method).
    pub(super) display: &'a str,
    pub(super) is_api: bool,
    pub(super) is_test_helper: bool,
    /// Set when the declaration is excluded from its checks whatever the
    /// marker says — the text says which exemption applies.
    pub(super) exempt: Option<&'static str>,
    /// Whether production uses it; `None` when the name cannot be attributed.
    pub(super) used: Option<bool>,
    /// The words that differ by declaration kind.
    pub(super) kind: Kind,
}

/// What a message has to call things, which differs between a function and a
/// type: how production uses it, and which check reports it when the marker
/// goes. Getting the second wrong sends the author looking for a `DEAD_CODE`
/// finding on a struct.
#[derive(Clone, Copy)]
pub(super) struct Kind {
    /// "uses" a function (a call, or as a value), "refers to" a type, "reads" a
    /// field.
    pub(super) verb: &'static str,
    /// "dead-code" for DRY-002, "dead-type" for DRY-006, "unread-field" for
    /// DRY-007.
    pub(super) finding: &'static str,
}

/// Operation: constant, no own calls.
pub(super) const FUNCTION: Kind = Kind {
    verb: "uses",
    finding: "dead-code",
};

/// Why a marker in test code changes nothing.
const IN_TEST_CODE: &str = "it is test code, where a marker excuses nothing: what \
     tests use is in use, and the untested check leaves test code out";

/// Operation: constant, no own calls.
const TYPE: Kind = Kind {
    verb: "refers to",
    finding: "dead-type",
};

/// A type in use, whose marker excuses a field.
/// Operation: constant, no own calls.
const TYPE_OF_FIELD: Kind = Kind {
    finding: FIELD.finding,
    ..TYPE
};

/// Operation: constant, no own calls.
const FIELD: Kind = Kind {
    verb: "reads",
    finding: "unread-field",
};

/// Both declaration kinds reduced to the shape the verdicts are decided on.
/// Integration: two conversions concatenated.
pub(super) fn collect_marked<'a>(
    ctx: &'a MarkerContext<'a>,
    marker: MarkerKind,
) -> Vec<Marked<'a>> {
    let ambiguous = ambiguous_names(ctx);
    let mut out = marked_fns(ctx, &ambiguous);
    out.extend(marked_types(ctx, &ambiguous, marker));
    out.extend(marked_fields(ctx));
    out
}

/// Operation: per-function projection, own calls hidden in the closure.
fn marked_fns<'a>(ctx: &'a MarkerContext<'a>, ambiguous: &HashSet<&str>) -> Vec<Marked<'a>> {
    ctx.declared_fns
        .iter()
        .map(|d| Marked {
            file: &d.file,
            line: d.line,
            column: d.column,
            name: &d.name,
            display: &d.qualified_name,
            is_public: true,
            is_api: d.is_api,
            is_test_helper: d.is_test_helper,
            // What `should_exclude_uncalled` and `tq::untested` both leave out
            // whatever the markers say: a leading `_` is no excuse from the
            // untested check, so it is none here.
            exempt: match d.is_test {
                true => Some(IN_TEST_CODE),
                false => (d.is_main || d.is_trait_impl || d.dead_code_exempt).then_some(
                    "it is already exempt from the dead-code and untested checks (it is \
                     `main`, a trait-impl method, or exempt from dead-code analysis: an \
                     #[allow(dead_code)] in force, or an entry point called from outside, \
                     such as #[no_mangle] or #[pymethods])",
                ),
            },
            used: production_use(ctx, (&d.file, (d.line, d.column), &d.name), || {
                attributed_use(&d.qualified_name, &d.name, ctx.prod_calls, ambiguous)
            }),
            kind: FUNCTION,
        })
        .collect()
}

/// A marker on a type also speaks for its fields, so one that excuses an unread
/// field, or may do so, is not spent by a use of the type.
/// Operation: per-type projection, own calls hidden in the closure.
fn marked_types<'a>(
    ctx: &'a MarkerContext<'a>,
    ambiguous: &HashSet<&str>,
    marker: MarkerKind,
) -> Vec<Marked<'a>> {
    let excused = excused_fields(ctx, marker);
    let excuses = |d: &DeclaredType| excused.get(&(d.file.as_str(), d.line, d.column)).copied();
    ctx.declared_types
        .iter()
        .map(|d| Marked {
            file: &d.file,
            line: d.line,
            column: d.column,
            name: &d.name,
            display: &d.name,
            is_public: true,
            is_api: d.is_api,
            is_test_helper: d.is_test_helper,
            // Mirrors `dead_types::excluded` minus the marker flags.
            // A leading `_` excuses the type, not its fields: a marker that
            // may excuse one of them has work to do.
            exempt: match d.is_test {
                true => Some(IN_TEST_CODE),
                false => (d.dead_code_exempt || d.name.starts_with('_') && excuses(d).is_none())
                    .then_some(
                        "it is already exempt from the dead-type check (exempt from dead-code \
                     analysis: an #[allow(dead_code)] in force, or an export such as \
                     #[no_mangle] or #[wasm_bindgen]; or its name starts with `_`)",
                    ),
            },
            used: production_use(ctx, (&d.file, (d.line, d.column), &d.name), || {
                attributed_use(&d.name, &d.name, ctx.prod_refs, ambiguous)
            })
            .filter(|used| !used || excuses(d) != Some(false))
            .map(|used| used && excuses(d) != Some(true)),
            kind: if excuses(d) == Some(true) {
                TYPE_OF_FIELD
            } else {
                TYPE
            },
        })
        .collect()
}

/// The types, by file and line, with a field the marker excuses: `false` if that
/// is merely possible. `qual:api` reaches what code outside can read, and
/// `qual:test_helper` what the tests do.
/// Operation: one verdict per field, own calls in closures.
fn excused_fields<'a>(
    ctx: &MarkerContext<'a>,
    marker: MarkerKind,
) -> HashMap<(&'a str, usize, usize), bool> {
    // A marker excuses nothing in test code, which is no API.
    let is_judged = |d: &&DeclaredField| !is_excused_unmarked(d) && !d.is_test;
    let readers = |d: &DeclaredField| (ctx.readers_of)(d);
    let mut excused = HashMap::new();
    for field in ctx.declared_fields.iter().filter(is_judged) {
        let is_reached = marker == MarkerKind::TestHelper || field.is_public;
        let is_certain = match readers(field) {
            Verdict::Tests => true,
            Verdict::Nobody if marker == MarkerKind::Api => true,
            Verdict::Unclear => false,
            Verdict::Nobody | Verdict::Production => continue,
        };
        if is_reached {
            let of_type = (field.file.as_str(), field.type_line, field.type_column);
            let of_type = excused.entry(of_type);
            *of_type.or_insert(false) |= is_certain;
        }
    }
    excused
}

/// Whether a field can be named from outside is asked of its type, too.
/// Operation: per-field projection, own calls hidden in the closure.
fn marked_fields<'a>(ctx: &'a MarkerContext<'a>) -> Vec<Marked<'a>> {
    let readers = |d: &DeclaredField| (ctx.readers_of)(d);
    ctx.declared_fields
        .iter()
        .map(|d| Marked {
            file: &d.file,
            line: d.line,
            column: d.column,
            name: &d.type_name,
            display: &d.name,
            is_public: d.is_public,
            is_api: d.is_api,
            is_test_helper: d.is_test_helper,
            exempt: match d.is_test {
                true => Some(IN_TEST_CODE),
                false => is_excused_unmarked(d).then_some(
                    "it is already exempt from the unread-field check (exempt from \
                     dead-code analysis: an #[allow(dead_code)] in force; read by a derive \
                     or an attribute of its type; or its name starts with `_`)",
                ),
            },
            used: match readers(d) {
                Verdict::Production => Some(true),
                Verdict::Tests | Verdict::Nobody => Some(false),
                Verdict::Unclear => None,
            },
            kind: FIELD,
        })
        .collect()
}

/// Whether production uses the declaration. A use of the name is none if the
/// index shows that it means something else.
/// Operation: verdict dispatch, own call in the closure.
fn production_use(
    ctx: &MarkerContext<'_>,
    declaration: Declaration<'_>,
    by_name: impl Fn() -> Option<bool>,
) -> Option<bool> {
    match ctx.resolved.verdict(declaration) {
        Verdict::Tests | Verdict::Nobody => Some(false),
        Verdict::Production | Verdict::Unclear => by_name(),
    }
}

/// Whether production uses the declaration, or `None` when that cannot be
/// attributed.
///
/// Both evidence sets are keyed by bare name: the call collector records a path
/// call by its **last segment**, and the reference collector records every name
/// occurrence. If another declaration shares that name, the use cannot be
/// pinned to either — and claiming it would tell the author to delete a marker
/// that is still holding back a finding. A qualified `Type::method` match is
/// specific enough to attribute and always counts.
/// Operation: name lookup with an ambiguity gate.
fn attributed_use(
    qualified: &str,
    bare: &str,
    used_names: &HashSet<String>,
    ambiguous: &HashSet<&str>,
) -> Option<bool> {
    if qualified != bare && used_names.contains(qualified) {
        return Some(true);
    }
    if ambiguous.contains(bare) {
        return None;
    }
    Some(used_names.contains(bare))
}

/// Bare names declared more than once — a use recorded under such a name cannot
/// be attributed to one declaration. Functions and types share one namespace
/// here because both evidence sets are keyed by bare name, so a function called
/// `Entry` would otherwise vouch for a type called `Entry`.
/// Operation: frequency count over both declaration kinds.
fn ambiguous_names<'a>(ctx: &'a MarkerContext<'a>) -> HashSet<&'a str> {
    let names = ctx
        .declared_fns
        .iter()
        .map(|d| d.name.as_str())
        .chain(ctx.declared_types.iter().map(|d| d.name.as_str()));
    let mut seen: HashSet<&str> = HashSet::new();
    let mut twice: HashSet<&str> = HashSet::new();
    names.for_each(|n| {
        if !seen.insert(n) {
            twice.insert(n);
        }
    });
    twice
}
