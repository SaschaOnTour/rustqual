use crate::adapters::shared::path_segments::segments;

/// A `::` inside type arguments belongs to the argument, the `>` of an arrow
/// closes nothing, nor does a bracket in a `char` literal (#89 R6-08).
#[test]
fn a_path_is_cut_outside_its_type_arguments() {
    let cases: &[(&str, &[&str])] = &[
        ("a", &["a"]),
        ("m::a", &["m", "a"]),
        ("G<m::Two>::a", &["G<m::Two>", "a"]),
        ("crate::G<Vec<m::A>>::a", &["crate", "G<Vec<m::A>>", "a"]),
        ("G<fn(u8)->m::B>::a", &["G<fn(u8)->m::B>", "a"]),
        ("G<'<'>::a", &["G<'<'>", "a"]),
        ("G<'>'>::a", &["G<'>'>", "a"]),
        ("G<'\\''>::a", &["G<'\\''>", "a"]),
        ("G<'\\\\'>::a", &["G<'\\\\'>", "a"]),
        ("G<'\\u{3c}'>::a", &["G<'\\u{3c}'>", "a"]),
        ("G<'a, m::C>::a", &["G<'a, m::C>", "a"]),
        ("G<'a>::a", &["G<'a>", "a"]),
        ("G<'\\'','<'>::a", &["G<'\\'','<'>", "a"]),
        ("::ext::a", &["", "ext", "a"]),
    ];
    for (path, expected) in cases {
        assert_eq!(segments(path), *expected, "{path}");
    }
}
