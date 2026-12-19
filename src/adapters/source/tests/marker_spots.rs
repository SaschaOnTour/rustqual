//! Which item an annotation is taken to stand above, and how far it reaches.

use crate::adapters::source::marker_spots::Places;

/// `(source, the marker's line, its spot as (line, start, header, last))`.
type Case = (&'static str, usize, (usize, usize, usize, usize));

const CASES: &[Case] = &[
    ("// m\nfn a() {\n}\nfn b() {}", 1, (1, 2, 2, 3)),
    ("// m\n// why\n\n// other\nfn a() {}", 1, (2, 5, 5, 5)),
    ("// m\n#[x(\n a,\n)]\n#[y]\npub\nfn a() {}", 1, (1, 2, 7, 7)),
    ("/// d\n// m\n#[x]\nfn a() {}", 2, (2, 3, 4, 4)),
    ("// m\nuse a::{\n b,\n c,\n};\nfn d() {}", 1, (1, 2, 2, 5)),
    // An impl reaches to its end, a method up to the next one.
    (
        "// m\nimpl S {\n const A: u8 = 1;\n fn a() {}\n}",
        1,
        (1, 2, 2, 5),
    ),
    (
        "impl S {\n // m\n fn a() {\n }\n fn b() {}\n}",
        2,
        (2, 3, 3, 4),
    ),
    ("trait T {\n // m\n fn a();\n fn b();\n}", 2, (2, 3, 3, 3)),
    (
        "extern \"C\" {\n // m\n fn a();\n fn b();\n}",
        2,
        (2, 3, 3, 3),
    ),
    // Above a statement: the function around it, to its end or an inner item.
    (
        "fn a() {\n // m\n b();\n c();\n}\nfn d() {}",
        2,
        (2, 3, 3, 5),
    ),
    ("fn a() {\n // m\n b();\n fn c() {}\n}", 2, (2, 3, 3, 3)),
    // Nothing below it but the end of the block, or of the file.
    ("fn a() {\n // m\n}\nfn d() {}", 2, (2, 3, 3, 3)),
    ("fn a() {}\n// m", 2, (2, 2, 2, 2)),
    ("// m\n/* why\n   more */\nfn a() {}", 1, (1, 4, 4, 4)),
];

#[test]
fn an_annotation_belongs_to_what_begins_below_it() {
    for (source, line, expected) in CASES {
        let syntax = syn::parse_file(source).expect("fixture must parse");
        let spot = Places::of(source, &syntax).spot(*line);
        let found = (spot.line, spot.start, spot.header, spot.last);
        assert_eq!(found, *expected, "{source}");
    }
}
