//! What the production-line count leaves out: the items `#[cfg(test)]` marks
//! and nothing after them, and comments but not what merely looks like one
//! inside a literal.

use super::*;

/// A label, a source text and its expected production-line count.
type Case = (&'static str, &'static str, usize);

/// Assert the count for each case, reporting every
/// failing case at once.
fn check(cases: &[Case]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(label, source, expected)| {
            let got = count_production_lines(source, &[]);
            (got != *expected).then(|| format!("{label}: expected {expected}, got {got}"))
        })
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

const AFTER_A_CFG_TEST_ITEM: &[Case] = &[
    (
        "function",
        "fn a() {}\n#[cfg(test)]\nfn t() {\n    x();\n}\nfn b() {}\n",
        2,
    ),
    (
        "out-of-line mod",
        "#[cfg(test)]\nmod tests;\nfn a() {}\nfn b() {}\n",
        2,
    ),
    (
        "inline mod",
        "#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn a() {}\n",
        1,
    ),
    (
        "use",
        "#[cfg(test)]\nuse a::{\n    b,\n    c,\n};\nfn a() {}\n",
        1,
    ),
    (
        "const with braces",
        "#[cfg(test)]\nconst C: S = S {\n    x: 1,\n};\nfn a() {}\n",
        1,
    ),
    (
        "two items",
        "#[cfg(test)]\nmod a;\nfn a() {}\n#[cfg(test)]\nmod b;\nfn b() {}\n",
        2,
    ),
    ("same line", "#[cfg(test)] mod t; fn a() {}\n", 1),
];

#[test]
fn counting_goes_on_after_a_cfg_test_item() {
    check(AFTER_A_CFG_TEST_ITEM);
}

const ONLY_THE_MARKED_ITEM: &[Case] = &[
        (
            "method",
            "impl S {\n    fn a(&self) {}\n    #[cfg(test)]\n    fn t(&self) {\n        x();\n    }\n    fn b(&self) {}\n}\n",
            4,
        ),
        (
            "trait method",
            "trait T {\n    #[cfg(test)]\n    fn t(&self) {}\n    fn a(&self);\n}\n",
            3,
        ),
        (
            "foreign item",
            "extern \"C\" {\n    #[cfg(test)]\n    fn t();\n    fn a();\n}\n",
            3,
        ),
        (
            "nested in a production mod",
            "mod m {\n    #[cfg(test)]\n    mod tests;\n    fn a() {}\n}\n",
            3,
        ),
        (
            "behind another attribute",
            "#[allow(unused)]\n#[cfg(test)]\nfn t() {}\nfn a() {}\n",
            1,
        ),
        ("cfg(not(test))", "#[cfg(not(test))]\nfn a() {}\n", 2),
        (
            "attribute text in a string",
            "const S: &str = \"\n#[cfg(test)]\nmod t;\n\";\nfn a() {}\n",
            5,
        ),
];

#[test]
fn only_the_marked_item_is_skipped() {
    check(ONLY_THE_MARKED_ITEM);
}

const COMMENT_MARKS_IN_LITERALS: &[Case] = &[
    (
        "block opener",
        "const P: &str = \"/sections/*/anchor\";\nfn a() {}\nfn b() {}\n",
        3,
    ),
    (
        "escaped quote",
        "const P: &str = \"a\\\"/*\";\nfn a() {}\n",
        2,
    ),
    (
        "escaped backslash",
        "const P: &str = \"a\\\\\"; /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "multi-line string",
        "const P: &str = \"first\n/* second\n// third\";\nfn a() {}\n",
        4,
    ),
    ("raw", "const P: &str = r\"C:\\*\\\";\nfn a() {}\n", 2),
    (
        "raw with hashes",
        "const P: &str = r#\"say \"/*\" now\"#;\nfn a() {}\n",
        2,
    ),
    (
        "multi-line raw",
        "const P: &str = r##\"a \"#\n/* b\n// c\"##;\nfn a() {}\n",
        4,
    ),
    ("byte string", "const P: &[u8] = b\"/*\";\nfn a() {}\n", 2),
    (
        "raw byte string",
        "const P: &[u8] = br#\"\"/*\"#;\nfn a() {}\n",
        2,
    ),
    ("c string", "const P: &CStr = c\"/*\";\nfn a() {}\n", 2),
    (
        "raw c string",
        "const P: &CStr = cr#\"\"/*\"#;\nfn a() {}\n",
        2,
    ),
];

#[test]
fn comment_marks_inside_literals_are_not_comments() {
    check(COMMENT_MARKS_IN_LITERALS);
}

const QUOTES_THAT_OPEN_NO_STRING: &[Case] = &[
    (
        "char literal",
        "const Q: char = '\"'; /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "byte literal",
        "const Q: u8 = b'\"'; /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "escaped char",
        "const Q: char = '\\''; /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "unicode escape",
        "const Q: char = '\\u{22}'; /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "lifetimes",
        "fn f<'a, 'b>(x: &'a str, y: &'b str) {} /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "raw identifier",
        "fn r#type() {} /* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "identifier ending in r",
        "m!(bar\"\\\"/*\");\nfn a() {}\n",
        2,
    ),
    (
        "quote in block comment",
        "/* a \" b */\n/* c\n   c */\nfn a() {}\n",
        1,
    ),
    (
        "quote in line comment",
        "// a \" b\n/* c\n   c */\nfn a() {}\n",
        1,
    ),
];

#[test]
fn a_quote_that_opens_no_string_hides_no_comment() {
    check(QUOTES_THAT_OPEN_NO_STRING);
}

const BOUNDARIES: &[Case] = &[
    (
        "raw string closes",
        "const P: &str = r#\"x\"#;\n/* c\n   c */\nfn a() {}\n",
        2,
    ),
    (
        "raw string without hashes closes",
        "const P: &str = r\"x\";\n// c\nfn a() {}\n",
        2,
    ),
    (
        "cfg(any(test, ..)) is production",
        "#[cfg(any(test, feature = \"mock\"))]\npub fn a() {}\n",
        2,
    ),
    (
        "a file-level #![cfg(test)] is still measured",
        "#![cfg(test)]\nfn a() {}\nfn b() {}\n",
        3,
    ),
    ("byte order mark", "\u{feff}// header\nfn a() {}\n", 1),
    (
        "safe items of an unsafe extern block",
        "unsafe extern \"C\" {\n    #[cfg(test)]\n    safe fn t();\n    #[cfg(test)]\n    pub safe static X: u8;\n    #[cfg(test)]\n    unsafe fn u();\n}\n",
        2,
    ),
];

#[test]
fn literals_and_exclusions_end_where_they_should() {
    check(BOUNDARIES);
}

#[test]
fn a_non_ascii_character_before_a_cfg_test_item_on_its_line_shifts_nothing() {
    // The spans count characters, so a multi-byte one in front of the item
    // must not move where the blanked region starts.
    check(&[
        (
            "after a comment",
            "fn a() {}\n/* äöü ✓ */ #[cfg(test)] fn t() { x(); }\nfn b() {}\n",
            2,
        ),
        (
            "after a literal",
            "fn a() { let s = \"äö✓\"; } #[cfg(test)] fn t() {\n    x();\n}\nfn b() {}\n",
            2,
        ),
    ]);
}
