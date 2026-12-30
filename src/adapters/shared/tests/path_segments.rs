use crate::adapters::shared::path_segments::segments;

/// A `::` inside type arguments belongs to the argument, the `>` of an arrow
/// closes nothing.
#[test]
fn a_path_is_cut_outside_its_type_arguments() {
    let cases: &[(&str, &[&str])] = &[
        ("a", &["a"]),
        ("m::a", &["m", "a"]),
        ("G<m::Two>::a", &["G<m::Two>", "a"]),
        ("crate::G<Vec<m::A>>::a", &["crate", "G<Vec<m::A>>", "a"]),
        ("G<fn(u8)->m::B>::a", &["G<fn(u8)->m::B>", "a"]),
        ("G<u8>::a@T", &["G<u8>", "a@T"]),
        ("::ext::a", &["", "ext", "a"]),
    ];
    for (path, expected) in cases {
        assert_eq!(segments(path), *expected, "{path}");
    }
}
