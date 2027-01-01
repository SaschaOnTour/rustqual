//! Stale `// qual:api` / `// qual:test_helper` detection.
//!
//! Unlike `qual:allow`, these two markers had no feedback loop: once written
//! they silence their checks forever, unverified. That makes a marker
//! ambiguous — it can mean "this is a real API entry point" or "this is dead
//! code nobody noticed" — and genuinely dead code hides behind the second
//! reading indefinitely.
//!
//! Both markers exist to excuse a function that *production never uses*:
//! `qual:api` for an entry point called from outside the crate, and
//! `qual:test_helper` for a helper only integration tests use. So the rule is
//! simply: **once production uses the function — calls it, or takes it as a value
//! — the excuse is spent** and the marker silences nothing.
//!
//! A use by the item itself, or by others nothing else reaches, is none: without
//! the marker such a ring is reported (`dry::call_rings`).
//!
//! It deliberately does not also require the function to be tested. The two
//! markers suppress DRY-002 (dead code) *and* TQ-003 (untested), but TQ-003
//! only fires for functions that already have production callers
//! (`tq::untested`) — so for a genuine outside-the-crate entry point the
//! TQ-003 exclusion never applies anyway. Requiring "and tested" would only
//! let a spent marker keep hiding a real TQ-003 finding. Removing a spent
//! marker can therefore surface an `untested` finding; that is the honest
//! signal, and the reported message says so.
//!
//! Only certain uses count. Where one is invisible or merely possible (dynamic
//! dispatch, a `use … as` alias, a name handed to a macro), the function reads
//! as unused and the marker is left alone — the safe direction. The same doubt
//! is why no message here tells anyone to delete the function.
//!
//! Note: this rides along with the TQ pass because that is where the marked
//! declarations and the production call set already exist; with
//! `[test_quality] enabled = false` the check does not run.

mod marked;

use std::collections::{HashMap, HashSet};

use marked::{collect_marked, Kind, Marked, FUNCTION};

use crate::adapters::analyzers::dry::resolved::{Resolved, Verdict as Readers};
use crate::adapters::shared::declared_field::DeclaredField;
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::declared_type::DeclaredType;
use crate::adapters::shared::marked_declaration::{marker_of, MarkerLines};
use crate::adapters::shared::reachability::ExternalReach;
use crate::domain::findings::{MarkerKind, OrphanKind, OrphanSuppression};
use crate::domain::MarkerSpot;
use crate::findings::ANNOTATION_WINDOW;

/// Everything the check needs about the analysed code. Bundled because the
/// two declaration kinds each bring their own "is it used" evidence.
pub(crate) struct MarkerContext<'a> {
    pub declared_fns: &'a [DeclaredFunction],
    pub declared_types: &'a [DeclaredType],
    pub declared_fields: &'a [DeclaredField],
    /// Who reads a field, whatever its markers say.
    pub readers_of: &'a dyn Fn(&DeclaredField) -> Readers,
    /// Names production calls or uses as a value — the evidence for a function.
    pub prod_calls: &'a HashSet<String>,
    /// Names production refers to — the evidence for a type or constant.
    pub prod_refs: &'a HashSet<String>,
    pub api_lines: &'a MarkerLines,
    pub test_helper_lines: &'a MarkerLines,
    pub reach: &'a ExternalReach,
    /// The files of `[tests].helper_paths`, whose items are test helpers
    /// without a marker.
    pub helper_files: &'a HashSet<String>,
    /// What an index says about a declaration the names cannot tell from its
    /// namesakes.
    pub resolved: &'a Resolved,
}

/// Report `qual:api` / `qual:test_helper` markers that silence nothing.
/// Integration: marked-declaration collection + per-marker passes.
pub(crate) fn detect_stale_marker_orphans(ctx: &MarkerContext<'_>) -> Vec<OrphanSuppression> {
    let of_marker = |marker| {
        if lines_for(ctx, marker).is_empty() {
            return Vec::new();
        }
        let marked = collect_marked(ctx, marker);
        let lines = lines_for(ctx, marker);
        let owners = nearest_owners(&marked, lines, marker);
        let blocks = Blocks::of(lines);
        let mut out = attached_orphans(&owners, &blocks, ctx, marker);
        out.extend(unattached_orphans(&marked, &owners, &blocks, lines, marker));
        out
    };
    // A declaration can carry BOTH markers; each is judged on its own, or the
    // second would sit unverified forever.
    let mut out = of_marker(MarkerKind::Api);
    out.extend(of_marker(MarkerKind::TestHelper));
    out.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
    out
}

/// Markers a declaration claims, with the verdict for each.
/// Integration: nearest-owner resolution + per-owner classification.
fn attached_orphans(
    owners: &[(usize, &Marked<'_>)],
    blocks: &Blocks<'_>,
    ctx: &MarkerContext<'_>,
    marker: MarkerKind,
) -> Vec<OrphanSuppression> {
    owners
        .iter()
        .filter_map(|&(line, m)| {
            let line = blocks.first(m.file, line);
            let by_path = marker == MarkerKind::TestHelper && ctx.helper_files.contains(m.file);
            let verdict = match by_path {
                true => Some(Verdict::NoEffectOnExempt { why: BY_PATH }),
                false => classify(m, ctx.reach, marker),
            };
            verdict.map(|verdict| orphan(m, line, marker, verdict))
        })
        .collect()
}

/// One owner per marker line: the declaration closest below it.
///
/// The annotation window is a flat look-back, so a marker on a one-line
/// declaration is also within reach of whatever follows it. Judging every
/// declaration in reach would report the *further* one's verdict against a
/// marker that is not its own — and since the two verdicts differ, that means
/// telling the author to delete a marker that is doing its job. The marking
/// passes are deliberately left as they are: marking one declaration too many
/// only ever suppresses a finding.
/// Operation: nearest-wins fold over the marked declarations.
fn nearest_owners<'a>(
    marked: &'a [Marked<'a>],
    lines: &MarkerLines,
    marker: MarkerKind,
) -> Vec<(usize, &'a Marked<'a>)> {
    let mut owners: HashMap<(&str, usize), &Marked<'_>> = HashMap::new();
    marked
        .iter()
        .filter(|m| carries(m, marker))
        .filter_map(|m| marker_of(lines, m.file, (m.line, Some(m.column))).map(|line| (m, line)))
        .for_each(|(m, line)| {
            let entry = owners.entry((m.file, line)).or_insert(m);
            if m.line < entry.line {
                *entry = m;
            }
        });
    let mut out: Vec<(usize, &Marked<'_>)> =
        owners.into_iter().map(|((_, line), m)| (line, m)).collect();
    out.sort_by_key(|(line, m)| (m.file, *line, m.line));
    out
}

/// Operation: marker → line index, no own calls.
fn lines_for<'a>(ctx: &'a MarkerContext<'a>, marker: MarkerKind) -> &'a MarkerLines {
    match marker {
        MarkerKind::TestHelper => ctx.test_helper_lines,
        _ => ctx.api_lines,
    }
}

/// Operation: flag lookup, no own calls.
fn carries(m: &Marked<'_>, marker: MarkerKind) -> bool {
    match marker {
        MarkerKind::TestHelper => m.is_test_helper,
        _ => m.is_api,
    }
}

/// Markers no declaration claims. Both markers only ever affect declaration-
/// level checks (DRY-002 for functions, DRY-006 for types and constants, DRY-007
/// for fields, TQ-003), so one sitting on a `pub use` re-export, a module or a trait
/// provably changes nothing — and would otherwise stay an unverified silencer
/// forever. And markers that stand again where one of their kind already
/// does the work.
///
/// Attachment is the one of the marking passes (`marker_of`): a marker counts
/// as claimed precisely when `mark_annotated` picked it up, so this can never
/// call a working marker unattached.
/// Operation: one pass over the spots, own calls in closures.
fn unattached_orphans(
    marked: &[Marked<'_>],
    owners: &[(usize, &Marked<'_>)],
    blocks: &Blocks<'_>,
    lines: &MarkerLines,
    marker: MarkerKind,
) -> Vec<OrphanSuppression> {
    let what = marker_word(marker);
    // Only a declaration that actually carries THIS marker claims its line — one
    // marked `qual:api` must not make a neighbouring `qual:test_helper` look
    // attached. Each block's owner is found once (`nearest_owners`).
    let claimed = owners.iter().map(|&(line, m)| ((m.file, line), m.display));
    let owners = Owners {
        marked: marked.iter().filter(|m| carries(m, marker)).collect(),
        claimed: claimed.collect(),
        lines,
        blocks,
    };
    let bare = |file: &String, line, reason, kind| OrphanSuppression {
        marker,
        file: file.clone(),
        line,
        dimensions: Vec::new(),
        target: None,
        reason: Some(reason),
        kind,
    };
    // Markers of one comment block share its last line: the first claims the
    // declaration, any other of them stands there again.
    let mut seen: HashSet<(&str, usize)> = HashSet::new();
    let mut out = Vec::new();
    for (file, spots) in lines {
        for spot in spots {
            let first = seen.insert((file.as_str(), spot.line));
            let judged = judge_spot(&owners, what, (file, spot), first);
            out.extend(judged.map(|(reason, kind)| bare(file, spot.annotation, reason, kind)));
        }
    }
    out
}

/// Why the marker at `spot` is reported, if it is: the first of its comment
/// block where it claims nothing (another marker nearer to the declaration
/// claims it, or there is none), any other one always, as it stands there
/// again.
/// Operation: one decision over the owners.
fn judge_spot(
    owners: &Owners<'_>,
    what: &str,
    (file, spot): (&str, &MarkerSpot),
    first: bool,
) -> Option<(String, OrphanKind)> {
    let of_block = owners.claimed.get(&(file, spot.line)).copied();
    let again = |name, line| Some((duplicate_reason(what, name, line), OrphanKind::Duplicate));
    let first_of_block = owners.blocks.first(file, spot.line);
    match (first, of_block) {
        (true, Some(_)) => None,
        (false, Some(name)) => again(name, first_of_block),
        (false, None) => again("", first_of_block),
        (true, None) => match owners.nearer(file, spot) {
            Some((name, line)) => again(name, line),
            None => Some((
                reason_for(Verdict::NotAttached, what, "", FUNCTION),
                OrphanKind::Stale,
            )),
        },
    }
}

/// The declarations carrying a marker, to find the one a marker belongs to.
struct Owners<'a> {
    marked: Vec<&'a Marked<'a>>,
    /// The declaration each comment block (file, last line) claims.
    claimed: HashMap<(&'a str, usize), &'a str>,
    lines: &'a MarkerLines,
    blocks: &'a Blocks<'a>,
}

impl Owners<'_> {
    /// The declaration `spot` reaches though a nearer marker of its kind
    /// took it: its name and the line of that marker.
    /// Operation: search, the attachment delegated.
    fn nearer(&self, file: &str, spot: &MarkerSpot) -> Option<(&str, usize)> {
        let named = |m: &&&Marked<'_>| {
            m.file == file && spot.names(m.line, Some(m.column), ANNOTATION_WINDOW)
        };
        let owner = self.marked.iter().find(named)?;
        let line = marker_of(self.lines, owner.file, (owner.line, Some(owner.column)))?;
        (line != spot.line).then_some((owner.display, self.blocks.first(file, line)))
    }
}

/// The line of the first marker of each comment block, by file and the
/// block's last line: where a finding about the block's marker points.
struct Blocks<'a> {
    first: HashMap<(&'a str, usize), usize>,
}

impl<'a> Blocks<'a> {
    /// Operation: one pass over the spots.
    fn of(lines: &'a MarkerLines) -> Self {
        let mut first: HashMap<(&str, usize), usize> = HashMap::new();
        for (file, spots) in lines {
            for spot in spots {
                let entry = first
                    .entry((file.as_str(), spot.line))
                    .or_insert(spot.annotation);
                *entry = (*entry).min(spot.annotation);
            }
        }
        Self { first }
    }

    /// The first marker of the block ending on `line`, or that line.
    /// Operation: lookup.
    fn first(&self, file: &str, line: usize) -> usize {
        self.first.get(&(file, line)).copied().unwrap_or(line)
    }
}

/// The remedy for a marker that stands twice above one declaration.
/// Operation: message assembly, no own calls.
fn duplicate_reason(what: &str, name: &str, nearer: usize) -> String {
    let above = match name.is_empty() {
        true => String::new(),
        false => format!(" above {name}"),
    };
    format!("{what} stands again{above} (as on line {nearer}) — remove one")
}

/// Why a `qual:test_helper` in a file of `[tests].helper_paths` does nothing.
const BY_PATH: &str = "its file is in `[tests] helper_paths`, which makes it a test helper already";

/// Why a marker is being reported — each variant maps to a different remedy,
/// so the message can tell the author exactly what to do.
#[derive(Clone, Copy)]
enum Verdict {
    /// The marker reaches no declaration at all — it sits on a module, a
    /// trait, a `pub use` re-export … A `use` is exposure, not a declaration:
    /// the `qual:api` belongs on the function or type it re-exports, where the
    /// dead-code checks decide.
    NotAttached,
    /// Attached, but that declaration is excluded from its checks anyway. The
    /// text names which exemption applies, since it differs by kind.
    NoEffectOnExempt { why: &'static str },
    /// `qual:api` on an item no outside consumer can name — the marker's
    /// premise is false. `called` refines the remedy; `None` when a name
    /// collision makes the call unattributable, which does not affect the
    /// verdict itself (reachability is decidable on its own).
    NeverApplied { called: Option<bool> },
    /// The marker was right once, but production calls the function now.
    Spent,
}

/// Decide whether a marked declaration must be reported, and why.
/// `qual:test_helper` is judged only by use: being unreachable from outside the
/// crate is its normal, intended state.
/// Integration: exemption check + reachability question.
fn classify(m: &Marked<'_>, reach: &ExternalReach, marker: MarkerKind) -> Option<Verdict> {
    // Excluded from its checks whatever the marker says, so the marker cannot
    // be doing anything here.
    if let Some(why) = m.exempt {
        return Some(Verdict::NoEffectOnExempt { why });
    }
    // Reachability is decidable on its own, so an unattributable use must not
    // hide a marker that could never have applied — it only blurs the remedy.
    let is_nameable = || m.is_public && reach.is_externally_reachable(m.file, m.name);
    if marker == MarkerKind::Api && !is_nameable() {
        return Some(Verdict::NeverApplied { called: m.used });
    }
    match m.used? {
        true => Some(Verdict::Spent),
        false => None,
    }
}

/// Operation: marker → its spelling, no own calls.
fn marker_word(marker: MarkerKind) -> &'static str {
    match marker {
        MarkerKind::TestHelper => "qual:test_helper",
        _ => "qual:api",
    }
}

/// Build the orphan finding for one stale marker.
/// Operation: struct construction, own calls hidden in the arguments.
fn orphan(m: &Marked<'_>, line: usize, marker: MarkerKind, verdict: Verdict) -> OrphanSuppression {
    OrphanSuppression {
        marker,
        file: m.file.to_string(),
        line,
        dimensions: Vec::new(),
        target: None,
        reason: Some(reason_for(verdict, marker_word(marker), m.display, m.kind)),
        kind: OrphanKind::Stale,
    }
}

/// The remedy for a marker that never applied. The shared half states the
/// cause; the tail depends on whether production uses the declaration — and
/// when a name collision leaves that open, says so instead of guessing.
/// Operation: message assembly, no own calls.
fn never_applied_reason(what: &str, name: &str, called: Option<bool>, kind: Kind) -> String {
    let (verb, finding) = (kind.verb, kind.finding);
    let article = if finding.starts_with('u') { "an" } else { "a" };
    let head = format!(
        "{what} never applied here: {name} cannot be named from outside the crate \
         (it is not `pub`, or a module on its path is private)"
    );
    match called {
        Some(true) => format!("{head}, and production already {verb} it — remove the marker"),
        Some(false) => format!(
            "{head}, so there is no external consumer to excuse — remove the \
             marker (if nothing in the crate uses it either, {article} {finding} \
             finding will surface)"
        ),
        None => format!(
            "{head} — remove the marker; the names do not tell whether production \
             {verb} it, so whatever the {finding} and untested checks then report is the real state"
        ),
    }
}

/// The remedy text for one verdict — each says what the author must do next,
/// and what will happen once they do it.
/// Operation: verdict → message, own call hidden in the arm.
fn reason_for(verdict: Verdict, what: &str, name: &str, kind: Kind) -> String {
    let verb = kind.verb;
    match verdict {
        Verdict::NotAttached => format!(
            "{what} is not attached to any declaration — it only affects the \
             declaration-level checks (dead code, dead types, unread fields, untested), so above a \
             `pub use` re-export, a module, a trait or an `impl` it does nothing, nor \
             above code no build compiles (a `cfg` no build satisfies, `cfg(doc)`): put \
             it directly above the function or type it is meant for, or remove it"
        ),
        Verdict::NoEffectOnExempt { why } => {
            format!("{what} changes nothing for {name}: {why} — remove the marker")
        }
        Verdict::NeverApplied { called } => never_applied_reason(what, name, called, kind),
        Verdict::Spent => format!(
            "production {verb} {name}, so {what} excuses nothing — remove the marker \
             (if production calls it and nothing tests it, an untested finding will \
             surface: that is the point)"
        ),
    }
}
