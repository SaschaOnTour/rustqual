//! Function components that a macro renders as a tag, or a type argument names
//! (yew, leptos): a proc macro turns the function into a type, which rustqual
//! does not expand.

use super::*;

/// What DRY-002 says about the function `Comp` in `code`.
fn judged(code: &str) -> Option<String> {
    let warnings = detect_unmarked(code).into_iter();
    let found = warnings.into_iter().find(|w| w.function_name() == "Comp");
    found.map(|w| format!("{:?}", w.kind))
}

/// The functions DRY-002 reports in `code`.
pub(super) fn dead(code: &str) -> Vec<String> {
    let warnings = detect_unmarked(code).into_iter();
    warnings.map(|w| w.function_name().to_string()).collect()
}

#[test]
fn a_component_rendered_as_a_tag_is_in_use() {
    for user in [
        "html! { <Comp a=1 /> }",
        "html! { <div class=\"a\"><Comp a={1} /></div> }",
        "html! { <Comp>{ \"x\" }</Comp> }",
        "html! { <Comp {x} /> }",
        "view! { <Comp/> }",
        "view! { <ul><For each=items key=|i| i.id let:i><Comp i=i/></For></ul> }",
        "html! { <crate::Comp /> }",
        "html! { <ui::Comp a=1></ui::Comp> }",
        "html! { <::app::Comp /> }",
    ] {
        let code = format!("fn Comp() {{}}\nfn main() {{ {user}; }}");
        assert_eq!(judged(&code), None, "{user}");
    }
}

#[test]
fn a_component_named_as_a_type_is_in_use() {
    for user in [
        "yew::Renderer::<Comp>::new().render();",
        "let r: Renderer<Comp> = Renderer::new();",
        "mount::<crate::Comp>();",
        "select! { r = run::<Comp>() => {} }",
        "html! { <div>{ yew::Renderer::<Comp>::new() }</div> };",
    ] {
        let code = format!("#[function_component]\nfn Comp() {{}}\nfn main() {{ {user} }}");
        assert_eq!(judged(&code), None, "{user}");
    }
}

#[test]
fn a_tag_or_type_that_renders_nothing_keeps_nothing_alive() {
    for user in [
        "html! { <div>{ \"Comp\" }</div> };",
        "let s = stringify!(<Comp />);",
        "let s = stringify!(x as Comp);",
        "html! { <p>{ stringify!(<Comp />) }</p> };",
        "let r: std::fmt::Comp = x();",
        "html! { <p>{ { let _ = None::<std::fmt::Comp>; \"hi\" } }</p> };",
        "let r: Renderer<Other> = Renderer::new();",
    ] {
        let code = format!("#[component]\nfn Comp() {{}}\nfn main() {{ {user} }}");
        assert_eq!(judged(&code).as_deref(), Some("Uncalled"), "{user}");
    }
}

#[test]
fn rust_code_inside_markup_is_no_tag() {
    for user in [
        "let Comp = 2; html! { <div>{ (1 < Comp).to_string() }</div> };",
        "let Comp = 2; view! { <div>{ (1 << Comp).to_string() }</div> };",
        "let Comp = 2; ext::take!(key: 1 < Comp);",
    ] {
        let code = format!("fn Comp() {{}}\nfn main() {{ {user} }}");
        assert_eq!(judged(&code).as_deref(), Some("Uncalled"), "{user}");
    }
}

#[test]
fn a_type_names_only_a_component() {
    // A function the type stands for is one a component attribute made.
    for user in [
        "pub type Comp<'a> = Generic<'a, str>; fn main() { let c: Comp = x(); }",
        "fn main() { fn pick<Comp: Copy>(c: &Comp) {} }",
        "struct Comp { x: u8 } fn main() { let c: Comp = Comp { x: 1 }; }",
        "fn main() { let v: Option<Comp<u8>> = None; }",
    ] {
        let code = format!("fn Comp() {{}}\n{user}");
        assert_eq!(judged(&code).as_deref(), Some("Uncalled"), "{user}");
    }
}

#[test]
fn a_type_of_the_same_name_keeps_a_component_alive_known_limit() {
    // Dead as a function, but a type of that name could be the one the
    // component macro made of it.
    let code = "#[function_component]\nfn Comp() {}\n\
                pub type Comp<'a> = Generic<'a, str>; fn main() { let c: Comp = x(); }";
    assert_eq!(judged(code), None);
}

#[test]
fn a_type_alias_of_an_import_does_not_lead_to_its_original() {
    let code = "mod sys { pub use libc::stat as Stat; }\n\
                fn stat() {}\nfn main() { let s: sys::Stat = x(); }";
    assert_eq!(dead(code), ["stat"]);
}

#[test]
fn a_lower_case_tag_or_type_is_no_component() {
    for user in [
        "html! { <comp class=\"a\" /> };",
        "let s: libc::comp = x();",
    ] {
        let code = format!("fn comp() {{}}\nfn main() {{ {user} }}");
        assert_eq!(dead(&code), ["comp"], "{user}");
    }
}

#[test]
fn a_tag_in_a_macro_nobody_invokes_keeps_its_component_alive() {
    // As a call there does: the invocation may be where the walk cannot see it.
    let code = "#[function_component]\nfn Comp() {}\n\
                fn main() { macro_rules! unused { () => { html! { <Comp /> } }; } }";
    assert_eq!(dead(code), Vec::<String>::new());
}

#[test]
fn a_tag_under_cfg_test_inside_markup_serves_only_tests() {
    let code = "#[function_component]\nfn Comp() {}\n\
                fn main() { html! { <div>{ { #[cfg(test)] let _ = html! { <Comp/> }; \"hi\" } }</div> }; }";
    assert_eq!(judged(code).as_deref(), Some("TestOnly"));
}

#[test]
fn a_local_does_not_hide_a_tag() {
    // A tag names a type; a local is a value.
    for user in [
        "html! { <Comp /> };",
        "html! { <ui::Comp /> };",
        "view! { <crate::Comp/> };",
    ] {
        let code =
            format!("#[function_component]\nfn Comp() {{}}\nfn main() {{ let Comp = 2; {user} }}");
        assert_eq!(judged(&code), None, "{user}");
    }
}

#[test]
fn a_comparison_left_unread_reads_as_a_tag_known_limit() {
    // The value runs into the next label, so the piece is not read as Rust.
    let code = "fn Comp() {}\nfn main() { let Comp = 2; ext::take!(a = 1 < Comp b = 2); }";
    assert_eq!(judged(code), None);
}

#[test]
fn a_router_renders_the_components_its_routes_name() {
    let of = |derived: &str| {
        let code = format!(
            "#[component] fn Home() {{}} #[component] fn Frame() {{}} #[component] fn Page() {{}} \
             #[component] fn Card() {{}} \
             #[derive(Clone, {derived})] enum Route {{ \
             #[layout(Frame)] #[route(\"/\")] Home {{}}, #[route(\"/p\", Page)] Other {{}} }}"
        );
        let found = detect_unmarked(&code);
        let names = found.iter().map(|w| w.function_name().to_string());
        names.collect::<Vec<_>>()
    };
    assert_eq!(of("Routable"), ["Card"]);
    assert_eq!(of("dioxus_router::Routable"), ["Card"]);
    assert_eq!(of("Debug"), ["Home", "Frame", "Page", "Card"]);
}

#[test]
fn a_server_function_is_used_through_the_type_made_of_it() {
    let used = "fn main() { let add = ServerAction::<AddTodo>::new(); }";
    for server in [
        "#[server]\nasync fn add_todo() {}\n",
        "#[server(endpoint = \"add\")]\nasync fn add_todo() {}\n",
        "#[server(AddTodo)]\nasync fn add() {}\n",
        "#[server(AddTodo, \"/api\")]\nasync fn add() {}\n",
        "#[server(name = AddTodo, prefix = \"/api\")]\nasync fn add() {}\n",
        "#[server(prefix = \"/api\", name = AddTodo)]\nasync fn add() {}\n",
    ] {
        let code = format!("{server}{used}");
        assert!(detect_unmarked(&code).is_empty(), "{code}");
        let code = format!("{server}fn main() {{}}");
        assert_eq!(detect_unmarked(&code).len(), 1, "{code}");
    }
}

#[test]
fn a_route_names_what_may_be_a_page_and_in_its_own_build() {
    let routes = "#[derive(Routable)] enum Route { #[redirect(\"/:id\", |id: u8| x)] Home {} }";
    // dioxus asks for no `#[component]` where there are no props.
    let home = format!("fn Home() -> Element {{ x }} fn id() {{}} #[cfg(test)] {routes}");
    let found = detect_unmarked(&home);
    assert_eq!(names_of_kind(&found, DeadCodeKind::TestOnly), ["Home"]);
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["id"]);
    let found = detect_unmarked(&home.replace("#[cfg(test)]", ""));
    assert_eq!(names_of_kind(&found, DeadCodeKind::Uncalled), ["id"]);
}

#[test]
fn a_route_names_the_page_alone() {
    for (attributes, dead) in [
        ("#[route(\"/\")]", vec!["Nav", "pages", "view"]),
        ("#[route(\"/\", view)]", vec!["Home", "Nav", "pages"]),
        ("#[route(\"/\", pages::view)]", vec!["Home", "Nav", "pages"]),
        (
            "#[layout(pages::Nav)] #[route(\"/\", view)]",
            vec!["Home", "pages"],
        ),
        ("#[layout(Nav)] #[route(\"/\")]", vec!["pages", "view"]),
        // Each build has its own page.
        (
            "#[cfg_attr(unix, route(\"/\", view))] #[route(\"/\")]",
            vec!["Nav", "pages"],
        ),
        (
            "#[cfg_attr(test, route(\"/\", view))] #[route(\"/\")]",
            vec!["Nav", "pages", "view"],
        ),
    ] {
        let code = format!(
            "#[derive(Routable)] enum Route {{ {attributes} Home {{}} }} \
             fn view() {{}} fn pages() {{}} fn Home() {{}} fn Nav() {{}}"
        );
        let found = detect_unmarked(&code);
        let mut found: Vec<&str> = found.iter().map(|w| w.function_name()).collect();
        found.sort_unstable();
        assert_eq!(found, dead, "{attributes}");
    }
}

#[test]
fn a_route_names_a_page_in_snake_case() {
    let code = "#[derive(Routable)] enum Route { \
                #[route(\"/\", home_page)] Home {}, #[layout(nav_bar)] #[route(\"/b\")] About {} }\n\
                fn home_page() -> Element { x }\n\
                fn nav_bar() -> Element { x }\n\
                fn About() -> Element { x }";
    assert!(detect_unmarked(code).is_empty());
}

#[test]
fn only_what_a_router_reads_names_a_page() {
    for (attribute, dead) in [
        ("#[route(\"/\", Card)]", vec!["Home"]),
        ("#[cfg_attr(unix, layout(Card))]", vec![]),
        ("#[allow(Card)]", vec!["Card"]),
        // What the closure calls is in use all the same.
        ("#[redirect(\"/:c\", |c: u8| Card(c))]", vec![]),
    ] {
        let code = format!(
            "#[derive(Routable)] enum Route {{ {attribute} Home {{}} }} \
             fn Home() -> Element {{ x }} fn Card() -> usize {{ 1 }}"
        );
        let found = detect_unmarked(&code);
        let found: Vec<&str> = found.iter().map(|w| w.function_name()).collect();
        assert_eq!(found, dead, "{attribute}");
    }
}
