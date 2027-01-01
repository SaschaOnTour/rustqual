use crate::domain::MarkerSpot;

/// A marker on line 2, an item from line 3 to 20 with its name on line 8.
const SPOT: MarkerSpot = MarkerSpot {
    line: 2,
    annotation: 2,
    start: 3,
    header: 8,
    header_column: None,
    last: 20,
    end_column: None,
    inner_items: Vec::new(),
};

#[test]
fn a_window_counts_from_the_name_of_the_item() {
    for (target, window, expected) in [
        (1, 3, false),
        (2, 3, true),
        (8, 1, true),
        (9, 1, false),
        (10, 3, true),
        (11, 3, false),
        (20, 30, true),
        (21, 30, false),
    ] {
        assert_eq!(
            SPOT.reaches(target, None, window),
            expected,
            "{target} {window}"
        );
    }
}

#[test]
fn only_the_item_itself_is_named() {
    for (target, expected) in [(2, false), (3, true), (8, true), (9, false)] {
        assert_eq!(SPOT.names(target, None, 3), expected, "{target}");
    }
}

#[test]
fn blank_lines_count_towards_the_window() {
    let apart = MarkerSpot {
        start: 6,
        header: 6,
        ..SPOT
    };
    assert!(!apart.names(6, None, 3));
    assert!(!apart.reaches(6, None, 3));
    assert!(apart.names(6, None, 4));
    assert!(apart.reaches(6, None, 4));
    assert!(!apart.reaches(7, None, 4));
    // A finding on the comment in between is nearer than the code.
    assert!(apart.reaches(5, None, 3));
}

#[test]
fn a_bare_line_is_a_plain_window() {
    let spot = MarkerSpot::at(5);
    let reached: Vec<usize> = (0..12)
        .filter(|line| spot.reaches(*line, None, 3))
        .collect();
    assert_eq!(reached, [5, 6, 7, 8]);
}

/// An item ends where its last token does: what stands behind it on that line
/// is another item, and only its own name is named.
#[test]
fn a_column_tells_two_items_on_one_line_apart() {
    let spot = MarkerSpot {
        line: 1,
        annotation: 1,
        start: 2,
        header: 2,
        header_column: Some(7),
        last: 2,
        end_column: Some(13),
        inner_items: Vec::new(),
    };
    assert!(spot.names(2, Some(7), 3));
    assert!(!spot.names(2, Some(21), 3));
    assert!(spot.names(2, None, 3));
    assert!(spot.reaches(2, Some(7), 3));
    assert!(spot.reaches(2, Some(12), 3));
    assert!(!spot.reaches(2, Some(21), 3));
    assert!(spot.reaches(2, None, 3));
}

/// An item's end is the first position behind it: what starts there, with
/// no blank between (`fn a(){}use std::cmp::*;`), is not part of it (#89 R3-11).
#[test]
fn an_inner_item_ends_before_what_touches_it() {
    let inner = crate::domain::InnerItem {
        start: (3, 17),
        end: (3, 25),
    };
    assert!(inner.holds(3, Some(17)));
    assert!(inner.holds(3, Some(24)));
    assert!(!inner.holds(3, Some(25)), "the next item starts there");
    assert!(
        !inner.holds(3, None),
        "the line holds what is around it too"
    );
}

/// Without a column only the lines an inner item fills alone are its own: on
/// the lines where it begins and ends a finding may be the outer item's, and
/// taking it for the inner one's would keep the outer marker from it.
#[test]
fn without_a_column_an_inner_item_holds_only_the_lines_between() {
    let inner = crate::domain::InnerItem {
        start: (3, 4),
        end: (6, 5),
    };
    let held: Vec<usize> = (1..9).filter(|line| inner.holds(*line, None)).collect();
    assert_eq!(held, [4, 5]);
}
