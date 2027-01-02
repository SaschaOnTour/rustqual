//! How a function component gets the name a tag or a type uses: from its
//! attribute, leptos's PascalCase, a `use` alias — per context.

use super::components::dead;
use super::*;

#[test]
fn a_component_named_by_its_attribute_is_used_by_that_name() {
    for attr in [
        "function_component(Comp)",
        "component(Comp)",
        "yew::component(Comp)",
        "styled_component(Comp)",
        "cfg_attr(feature = \"csr\", component(Comp))",
    ] {
        let code = |user: &str| format!("#[{attr}]\nfn build() {{}}\nfn main() {{ {user} }}");
        for user in [
            "html! { <Comp /> };",
            "yew::Renderer::<Comp>::new().render();",
            "yew::start_app::<crate::Comp>();",
        ] {
            assert_eq!(dead(&code(user)), Vec::<String>::new(), "{attr} {user}");
        }
        assert_eq!(
            dead(&code("yew::Renderer::<Other>::new();")),
            ["build"],
            "{attr}"
        );
    }
}

#[test]
fn a_snake_case_component_is_used_by_its_pascal_case_name() {
    // leptos names `fn my_card` `MyCard`; `transparent` is an option, no name.
    let attrs = [
        "component",
        "leptos::component",
        "component(transparent)",
        "component(lazy)",
        "island",
    ];
    for attr in attrs {
        let code = |user: &str| format!("#[{attr}]\nfn my_card() {{}}\nfn main() {{ {user}; }}");
        assert_eq!(
            dead(&code("view! { <MyCard/> }")),
            Vec::<String>::new(),
            "{attr}"
        );
        assert_eq!(dead(&code("view! { <Other/> }")), ["my_card"], "{attr}");
    }
}

#[test]
fn a_lower_case_component_is_named_by_its_own_type() {
    // yew without a name makes `fn app` the type `app`; as a tag it is an element.
    let code = |user: &str| format!("#[function_component]\nfn app() {{}}\nfn main() {{ {user} }}");
    assert_eq!(
        dead(&code("yew::Renderer::<app>::new();")),
        Vec::<String>::new()
    );
    assert_eq!(dead(&code("html! { <app /> };")), ["app"]);
}

#[test]
fn only_a_component_attribute_gives_a_function_a_name() {
    let code = |attr: &str| {
        format!("#[{attr}(Comp)]\nfn build() {{}}\nfn main() {{ html! {{ <Comp /> }}; }}")
    };
    assert_eq!(dead(&code("yew::function_component")), Vec::<String>::new());
    assert_eq!(dead(&code("serial")), ["build"]);
}

#[test]
fn an_alias_of_a_component_names_it_as_a_type() {
    for program in [
        "#[function_component]\nfn Inner() {}\nuse crate::Inner as Comp;",
        "#[function_component]\nfn Inner() {}\nuse crate::Inner as Panel; use Panel as Comp;",
        "#[function_component(Inner)]\nfn inner() {}\nmod export { pub use crate::Inner as Comp; }",
    ] {
        for user in [
            "yew::Renderer::<Comp>::new();",
            "yew::Renderer::<export::Comp>::new();",
        ] {
            let code = format!("{program}\nfn main() {{ {user} }}");
            assert_eq!(dead(&code), Vec::<String>::new(), "{program} {user}");
        }
    }
}

#[test]
fn a_component_name_a_test_module_gives_serves_only_tests() {
    let code = "fn comp() {}\nfn main() { html! { <Comp /> }; }\n\
                #[cfg(test)]\nmod t { #[function_component(Comp)]\nfn comp() {} }";
    // The test module's component is not judged: in test code an attribute
    // macro may call what it stands on.
    assert_eq!(dead(code), ["comp"]);
}

#[test]
fn a_component_of_a_test_module_names_no_production_type() {
    // Production's `Stat` is the imported struct; the component of that name
    // exists in a test build only.
    let code = "mod m { pub struct stat { pub x: u8 } }\nuse m::stat as Stat;\nfn stat() {}\n\
                #[cfg(test)]\nmod t { #[function_component(Stat)]\nfn test_stat() {} }\n\
                fn main() { let _: Option<Stat> = None; }";
    // `test_stat` is not judged: in test code an attribute macro may call
    // what it stands on.
    assert_eq!(dead(code), ["stat"]);
}

#[test]
fn two_components_of_one_name_pool_known_limit() {
    // Bare-name grain: `ui::Comp` cannot be told from `other::Comp`.
    let code = "mod ui { #[function_component(Comp)] pub fn make_ui() {} }\n\
                mod other { #[function_component(Comp)] pub fn make_other() {} }\n\
                fn main() { html! { <ui::Comp /> }; }";
    assert_eq!(dead(code), Vec::<String>::new());
}

/// Each reported function with its kind.
pub(super) fn kinds(code: &str) -> Vec<(String, String)> {
    let warnings = detect_unmarked(code).into_iter();
    let mut found: Vec<_> = warnings
        .map(|w| (w.function_name().to_string(), format!("{:?}", w.kind)))
        .collect();
    found.sort();
    found
}

#[test]
fn a_component_of_a_test_module_is_named_as_a_type_in_its_tests() {
    // A type there reads as the tag does.
    for (decl, expected) in [
        ("#[function_component(Comp)]\nfn comp() {}", "comp"),
        (
            "#[function_component]\nfn Inner() {}\nuse Inner as Comp;",
            "Inner",
        ),
    ] {
        let code = |user: &str| {
            format!(
                "fn {expected}() {{}}\nfn main() {{}}\n#[cfg(test)]\nmod t {{ {decl}\n\
                 #[test] fn u() {{ {user} }} }}"
            )
        };
        let as_type = kinds(&code("let _ = yew::Renderer::<Comp>::new();"));
        let as_tag = kinds(&code("let _ = html! { <Comp /> };"));
        assert_eq!(as_type, as_tag, "{decl}");
        assert_eq!(
            as_type,
            [(expected.to_string(), "TestOnly".to_string())],
            "{decl}"
        );
    }
}

#[test]
fn a_component_of_a_test_file_names_no_production_type() {
    let parsed = parse2(
        "src/main.rs",
        "mod m { pub struct stat { pub x: u8 } }\nuse m::stat as Stat;\nfn stat() {}\n\
         fn main() { let _: Option<Stat> = None; }",
        "tests/t.rs",
        "#[function_component(Stat)]\nfn test_stat() {}",
    );
    let warnings = dead_code_warnings(&parsed);
    assert!(warnings.iter().any(|w| w.function_name() == "stat"));
}

#[test]
fn a_component_is_found_wherever_it_is_declared() {
    for code in [
        "fn outer() { #[function_component(Comp)]\nfn build() {}\nyew::Renderer::<Comp>::new(); }\n\
         fn main() { outer(); }",
        "#[cfg(test)]\nmod t {}\n#[function_component(Comp)]\nfn build() {}\n\
         fn main() { let r: Renderer<Comp> = x(); }",
    ] {
        assert_eq!(dead(code), Vec::<String>::new(), "{code}");
    }
}

#[test]
fn a_renamed_attribute_is_not_followed_known_limit() {
    let code = "use yew::function_component as fc;\n#[fc(Comp)]\nfn build() {}\n\
                fn main() { html! { <Comp /> }; }";
    assert_eq!(dead(code), ["build"], "{code}");
}

/// A raw identifier names the function without its `r#` (R4-14).
#[test]
fn a_raw_name_is_its_name() {
    let code = "#[function_component]\nfn r#Comp() {}\nfn main() { html! { <Comp /> }; }";
    assert_eq!(dead(code), Vec::<String>::new(), "{code}");
}

#[test]
fn a_name_the_attribute_gives_is_never_an_option() {
    // `lazy` and `transparent` are leptos's options, but yew takes them as names.
    for (attr, name) in [
        ("yew::component(lazy)", "lazy"),
        ("function_component(transparent)", "transparent"),
        ("component(lazy)", "lazy"),
    ] {
        let code =
            format!("#[{attr}]\nfn build() {{}}\nfn main() {{ yew::Renderer::<{name}>::new(); }}");
        assert_eq!(dead(&code), Vec::<String>::new(), "{attr}");
    }
}

#[test]
fn a_snake_case_name_is_pascal_cased_word_by_word() {
    for (own, used) in [
        ("größe", "Größe"),
        ("foo_äpfel", "FooÄpfel"),
        ("foo_2_bar", "Foo2Bar"),
        ("type_", "Type"),
    ] {
        let code = format!("#[component]\nfn {own}() {{}}\nfn main() {{ view! {{ <{used}/> }}; }}");
        assert_eq!(dead(&code), Vec::<String>::new(), "{own}");
    }
}

#[test]
fn a_pascal_case_name_the_macro_does_not_give_pools_known_limit() {
    // yew renames nothing, leptos keeps `user2_card`: a name too many only
    // keeps a dead component of that shape unreported.
    for (decl, used) in [
        ("#[function_component]\nfn my_card() {}", "MyCard"),
        ("#[component]\nfn user2_card() {}", "User2Card"),
    ] {
        let code = format!("{decl}\nfn main() {{ yew::Renderer::<{used}>::new(); }}");
        assert_eq!(dead(&code), Vec::<String>::new(), "{decl}");
    }
}

#[test]
fn a_component_with_a_given_name_has_no_pascal_case_one() {
    // Else `Option<u8>` keeps it alive.
    for attr in ["component", "yew::component", "function_component"] {
        let code =
            format!("#[{attr}(Card)]\nfn option() {{}}\nfn main() {{ let _: Option<u8> = None; }}");
        assert_eq!(dead(&code), ["option"], "{attr}");
    }
}

#[test]
fn a_snake_case_component_rendered_in_markup_is_alive() {
    // dioxus: a component is PascalCase or holds an underscore; an element
    // never does, so `div { .. }` still renders nothing of the workspace.
    for markup in [
        "div { child_component { key: 1 } }",
        "div { \"text\" child_component {} }",
        "match x { 1 => child_component {}, _ => div {} }",
    ] {
        let code = format!(
            "fn child_component() {{}}\nfn div() {{}}\nfn main() {{ rsx! {{ {markup} }}; }}"
        );
        assert_eq!(dead(&code), ["div"], "{markup}");
    }
}

#[test]
fn a_snake_case_field_or_variant_before_braces_is_no_render() {
    let code = "fn limit_off() {}\nfn reserve_more() {}\n\
                struct S { limit_off: bool }\n\
                macro_rules! m { ($this:ident) => { if !$this.limit_off { } }; }\n\
                fn main() { let s = S { limit_off: true }; m!(s); \
                go! { match op { Self::reserve_more { n } => n, if s.limit_off { 1 } } }; }";
    assert_eq!(dead(code), ["limit_off", "reserve_more"]);
}
