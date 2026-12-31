//! A `qual:allow` that stands again above the same item: the nearest does
//! the work, the others only count against the suppression ratio.

use std::collections::HashMap;

use super::orphan;
use crate::domain::findings::{OrphanKind, OrphanSuppression};
use crate::findings::Suppression;

/// The markers of one file that stand again above the same item: above the
/// same name, for the same dimensions, target and pin, in one comment block or
/// in two (an attribute between them). Each by its place in `sups`, with the
/// line of the one that does the work, the nearest. Markers above two
/// statements of one function belong to its item too, but stand above two
/// pieces of code (`start` behind the item's name) and are left alone; two
/// pins of one target are two markers, since the value decides which works.
/// Operation: grouping, no own calls.
pub(super) fn duplicates(sups: &[Suppression]) -> HashMap<usize, usize> {
    let key = |s: &Suppression| {
        let spot = &s.spot;
        let target = s.target.as_ref();
        let name = target.map(|t| t.name().to_string());
        let pin = target.and_then(|t| t.pin()).map(f64::to_bits);
        let statement = (spot.start > spot.header).then_some(spot.start);
        (
            statement,
            spot.header,
            spot.header_column,
            s.dimensions.clone(),
            name,
            pin,
        )
    };
    let mut kept: HashMap<_, usize> = HashMap::new();
    for (index, sup) in sups.iter().enumerate() {
        let entry = kept.entry(key(sup)).or_insert(index);
        if sup.spot.line > sups[*entry].spot.line {
            *entry = index;
        }
    }
    let doubled = |(index, sup): (usize, &Suppression)| {
        let keeper = kept[&key(sup)];
        (keeper != index).then_some((index, sups[keeper].spot.line))
    };
    sups.iter().enumerate().filter_map(doubled).collect()
}

/// The finding for a marker that stands again at line `nearer`.
/// Operation: message, construction delegated.
pub(super) fn duplicate_orphan(file: &str, sup: &Suppression, nearer: usize) -> OrphanSuppression {
    let place = match nearer == sup.spot.line {
        true => "in the same comment block".to_string(),
        false => format!("on line {nearer}, nearer to the item,"),
    };
    let reason = format!("the same marker stands again {place} and does the work — remove one");
    orphan(file, sup, OrphanKind::Duplicate, Some(reason))
}
