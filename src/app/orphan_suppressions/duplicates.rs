//! A `qual:allow` that stands again above the same item: the nearest does
//! the work, the others only count against the suppression ratio.

use std::collections::HashMap;

use super::orphan;
use crate::adapters::shared::marked_declaration::MarkerLines;
use crate::domain::findings::{MarkerKind, OrphanKind, OrphanSuppression};
use crate::domain::MarkerSpot;
use crate::findings::Suppression;

/// The markers of one file that stand again above the same item: above the
/// same name, for the same dimensions, target and pin, in one comment block or
/// in two (an attribute between them). Each by its place in `sups`, with the
/// place of the one that does the work, the nearest. A marker above a
/// statement has the statement's first line for its header, so markers above
/// two statements of one function are told apart; two blocks around an
/// attribute of one statement are then too (a missed duplicate, pinned). Two
/// pins of one target are two markers, since the value decides which works.
/// Operation: grouping, no own calls.
pub(super) fn duplicates(sups: &[Suppression]) -> HashMap<usize, usize> {
    let key = |s: &Suppression| {
        let spot = &s.spot;
        let target = s.target.as_ref();
        let name = target.map(|t| t.name().to_string());
        let pin = target.and_then(|t| t.pin()).map(f64::to_bits);
        (
            spot.header,
            spot.header_column,
            s.dimensions.clone(),
            name,
            pin,
        )
    };
    let nearness = |s: &Suppression| (s.spot.line, s.spot.annotation);
    let mut kept: HashMap<_, usize> = HashMap::new();
    for (index, sup) in sups.iter().enumerate() {
        let entry = kept.entry(key(sup)).or_insert(index);
        if nearness(sup) > nearness(&sups[*entry]) {
            *entry = index;
        }
    }
    let doubled = |(index, sup): (usize, &Suppression)| {
        let keeper = kept[&key(sup)];
        (keeper != index).then_some((index, keeper))
    };
    sups.iter().enumerate().filter_map(doubled).collect()
}

/// The finding for a marker that stands again as `nearer`, shown where it
/// stands, not where its comment block ends.
/// Operation: message, construction delegated.
pub(super) fn duplicate_orphan(
    file: &str,
    sup: &Suppression,
    nearer: &Suppression,
) -> OrphanSuppression {
    let line = nearer.spot.annotation;
    let place = match nearer.spot.line == sup.spot.line {
        true => format!("on line {line}, in the same comment block,"),
        false => format!("on line {line}, nearer to the item,"),
    };
    let reason = format!("the same marker stands again {place} and does the work — remove one");
    orphan(file, sup, OrphanKind::Duplicate, Some(reason))
}

/// The `qual:allow(unsafe)` markers that stand again above the same item:
/// the nearest does the work.
/// Operation: grouping per file, no own calls.
pub(crate) fn duplicate_unsafe_markers(lines: &MarkerLines) -> Vec<OrphanSuppression> {
    let mut out = Vec::new();
    for (file, spots) in lines {
        let key = |spot: &MarkerSpot| (spot.header, spot.header_column);
        let mut nearest: HashMap<_, &MarkerSpot> = HashMap::new();
        for spot in spots {
            let entry = nearest.entry(key(spot)).or_insert(spot);
            if (spot.line, spot.annotation) > (entry.line, entry.annotation) {
                *entry = spot;
            }
        }
        let doubled = spots.iter().filter(|spot| nearest[&key(spot)] != *spot);
        out.extend(doubled.map(|spot| OrphanSuppression {
            marker: MarkerKind::AllowUnsafe,
            file: file.clone(),
            line: spot.annotation,
            dimensions: Vec::new(),
            target: None,
            reason: Some(format!(
                "the same marker stands again on line {}, nearer to the item, and does the work — remove one",
                nearest[&key(spot)].annotation
            )),
            kind: OrphanKind::Duplicate,
        }));
    }
    out
}
