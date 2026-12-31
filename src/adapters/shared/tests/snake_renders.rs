//! A snake-case name before braces renders a component only where an element
//! of markup starts.

use crate::adapters::shared::snake_renders::snake_renders;

#[test]
fn a_render_is_read_where_an_element_starts() {
    for (markup, expected) in [
        ("first_one {}", &["first_one"][..]),
        (
            "div { first_one {} second_one {} }",
            &["first_one", "second_one"],
        ),
        (
            "a {}, first_one {}; second_one {}",
            &["first_one", "second_one"],
        ),
        ("\"text\" first_one {}", &["first_one"]),
        ("match x { 1 => first_one {} }", &["first_one"]),
        ("div {}", &[]),
        ("First {}", &[]),
        ("first_one(1)", &[]),
        ("if flag_on {}", &[]),
        ("s.field_on {}", &[]),
        ("Self::variant_on { n }", &[]),
        ("a > b_on {}", &[]),
    ] {
        let tokens: proc_macro2::TokenStream = markup.parse().unwrap();
        let mut found = snake_renders(&tokens);
        found.sort();
        assert_eq!(found, expected, "{markup}");
    }
}
