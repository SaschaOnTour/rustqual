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
        // dioxus 0.7 needs no comma after an attribute.
        ("div { class: my_class child_one {} }", &["child_one"]),
        (
            "button { onclick: move |_| go() child_one {} }",
            &["child_one"],
        ),
        ("ui::child_one {}", &["child_one"]),
        ("div { ui::nested::child_one {} }", &["child_one"]),
        ("Kind::variant_on { n }", &[]),
        ("ui::Kind::variant_on { n }", &[]),
        ("for x in items_on {}", &[]),
        ("while flag_on {}", &[]),
        ("match value_on {}", &[]),
    ] {
        let tokens: proc_macro2::TokenStream = markup.parse().unwrap();
        let mut found = snake_renders(&tokens);
        found.sort();
        assert_eq!(found, expected, "{markup}");
    }
}
