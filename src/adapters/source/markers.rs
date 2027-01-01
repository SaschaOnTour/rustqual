//! Collects the `// qual:…` annotations of the source files.

use std::collections::HashMap;

use super::literal_spans::literal_spans;
use super::marker_spots::Places;
use crate::adapters::shared::marked_declaration::MarkerLines;
use crate::adapters::suppression::qual_allow::{
    detect_invalid_qual_allow, is_test_helper_marker, InvalidQualAllow,
};
use crate::domain::MarkerSpot;
use crate::findings::{
    is_api_marker, is_recursive_marker, is_unsafe_allow_marker, parse_inverse_marker,
    parse_suppression, Suppression,
};

type Parsed = [(String, String, syn::File)];

/// What `read` makes of the annotations of each file, with the spot of each.
/// An annotation is alone on its line; text inside a string literal is none.
/// Files without one are left out.
/// Operation: line scan, own calls in closures.
fn collect<T>(
    parsed: &Parsed,
    read: impl Fn(usize, &str) -> Option<T>,
) -> HashMap<String, Vec<(MarkerSpot, T)>> {
    let of_file = |(path, source, syntax): &(String, String, syn::File)| {
        let found: Vec<(usize, usize, T)> = source
            .lines()
            .enumerate()
            .filter_map(|(at, text)| {
                let column = text.len() - text.trim_start().len();
                read(at + 1, text.trim()).map(|marker| (at + 1, column, marker))
            })
            .collect();
        if found.is_empty() {
            return None;
        }
        // The literals of the text as written: the syntax tree has lost what
        // no build has, whose strings are still in the text.
        let written = syn::parse_file(source).ok();
        let literals = literal_spans(written.as_ref().unwrap_or(syntax));
        let places = Places::of(source, syntax);
        let found = found.into_iter();
        let genuine: Vec<_> = found
            .filter(|(line, column, _)| !literals.covers(*line, *column))
            .map(|(line, _, marker)| (places.spot(line), marker))
            .collect();
        (!genuine.is_empty()).then(|| (path.clone(), genuine))
    };
    parsed.iter().filter_map(of_file).collect()
}

/// The spots of the annotations `is_marker` recognises, one for each: two in
/// one comment block share its spot, and the second is reported as standing
/// there again.
/// Operation: projection, own call in the closure.
fn collect_bare(parsed: &Parsed, is_marker: fn(&str) -> bool) -> MarkerLines {
    let found = || collect(parsed, |_, text| is_marker(text).then_some(()));
    let spots =
        |markers: Vec<(MarkerSpot, ())>| markers.into_iter().map(|(spot, ())| spot).collect();
    let files = found().into_iter();
    files.map(|(path, m)| (path, spots(m))).collect()
}

/// The `// qual:allow(…)` suppressions per file.
/// Operation: projection, own call in the closure.
pub(crate) fn collect_suppression_lines(parsed: &Parsed) -> HashMap<String, Vec<Suppression>> {
    let found = || collect(parsed, parse_suppression);
    let placed = |(spot, suppression)| Suppression {
        spot,
        ..suppression
    };
    let files = found().into_iter();
    files
        .map(|(path, all)| (path, all.into_iter().map(placed).collect()))
        .collect()
}

/// The `// qual:allow(…)` markers that do not parse, with their line. Kept
/// apart from the suppressions, which they must never act as: an empty
/// dimension list would silence everything in the window.
/// Operation: projection, own call in the closure.
pub(crate) fn collect_invalid_qual_allow_lines(
    parsed: &Parsed,
) -> HashMap<String, Vec<(usize, InvalidQualAllow)>> {
    let found = || collect(parsed, |_, text| detect_invalid_qual_allow(text));
    let files = found().into_iter();
    files
        .map(|(path, all)| {
            let lines = all.into_iter().map(|(spot, kind)| (spot.line, kind));
            (path, lines.collect())
        })
        .collect()
}

/// The `// qual:api` markers per file.
/// Trivial: delegates to `collect_bare`.
pub(crate) fn collect_api_lines(parsed: &Parsed) -> MarkerLines {
    collect_bare(parsed, is_api_marker)
}

/// The `// qual:test_helper` markers per file.
/// Trivial: delegates to `collect_bare`.
pub(crate) fn collect_test_helper_lines(parsed: &Parsed) -> MarkerLines {
    collect_bare(parsed, is_test_helper_marker)
}

/// The `// qual:allow(unsafe)` markers per file.
/// Trivial: delegates to `collect_bare`.
pub(crate) fn collect_unsafe_allow_lines(parsed: &Parsed) -> MarkerLines {
    collect_bare(parsed, is_unsafe_allow_marker)
}

/// The `// qual:recursive` markers per file.
/// Trivial: delegates to `collect_bare`.
pub(crate) fn collect_recursive_lines(parsed: &Parsed) -> MarkerLines {
    collect_bare(parsed, is_recursive_marker)
}

/// The `// qual:inverse(fn_name)` markers per file, with the name they give.
/// Trivial: delegates to `collect`.
pub(crate) fn collect_inverse_lines(parsed: &Parsed) -> HashMap<String, Vec<(MarkerSpot, String)>> {
    collect(parsed, |_, text| parse_inverse_marker(text))
}
