use crate::domain::MarkerSpot;

/// A marker on line 2, an item from line 3 to 20 with its name on line 8.
const SPOT: MarkerSpot = MarkerSpot {
    line: 2,
    start: 3,
    header: 8,
    last: 20,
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
        assert_eq!(SPOT.reaches(target, window), expected, "{target} {window}");
    }
}

#[test]
fn only_the_item_itself_is_named() {
    for (target, expected) in [(2, false), (3, true), (8, true), (9, false)] {
        assert_eq!(SPOT.names(target, 3), expected, "{target}");
    }
}

#[test]
fn blank_lines_count_towards_the_window() {
    let apart = MarkerSpot {
        start: 6,
        header: 6,
        ..SPOT
    };
    assert!(!apart.names(6, 3));
    assert!(!apart.reaches(6, 3));
    assert!(apart.names(6, 4));
    assert!(apart.reaches(6, 4));
    assert!(!apart.reaches(7, 4));
    // A finding on the comment in between is nearer than the code.
    assert!(apart.reaches(5, 3));
}

#[test]
fn a_bare_line_is_a_plain_window() {
    let spot = MarkerSpot::at(5);
    let reached: Vec<usize> = (0..12).filter(|line| spot.reaches(*line, 3)).collect();
    assert_eq!(reached, [5, 6, 7, 8]);
}
