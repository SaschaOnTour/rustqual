//! End to end: a component used only as a tag or a type is possibly used.
//! That silences dead code, and nothing else: it asks TQ-003 for no test and
//! spends no marker.

use super::analysed_as;
use crate::domain::findings::{DryFindingKind, TqFindingKind};

/// Components, each with the possible uses of the name it goes by.
const POSSIBLE: &[(&str, &[&str])] = &[
    (
        "#[function_component]\nfn Comp() {}",
        &[
            "html! { <Comp /> };",
            "let x = 1; html! { <Comp x={x} /> };",
            "let x = 1; html! { <Comp {x} /> };",
            "let r: Renderer<Comp> = x();",
        ],
    ),
    (
        "#[function_component(Comp)]\nfn build() {}",
        &["html! { <Comp /> };", "let r: Renderer<Comp> = x();"],
    ),
    (
        "#[component]\nfn my_card() {}",
        &["view! { <MyCard /> };", "let r: Renderer<MyCard> = x();"],
    ),
    (
        "fn user_roles() {}",
        &[
            "rsx! { div { user_roles { key: 1 } } };",
            "diesel::table! { user_roles { id -> Integer, } }",
        ],
    ),
];

#[test]
fn a_possible_use_of_a_component_needs_no_test() {
    for (decl, users) in POSSIBLE {
        for user in *users {
            let code = format!("{decl}\nfn main() {{ {user} }}");
            let findings = analysed_as("src/main.rs", &code).findings;
            let dead = findings.dry.iter().any(|f| {
                matches!(
                    f.kind,
                    DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly
                )
            });
            let mut tq = findings.test_quality.iter();
            let untested = tq.any(|f| f.kind == TqFindingKind::Untested);
            assert_eq!((dead, untested), (false, false), "{decl} {user}");
        }
    }
}

#[test]
fn a_possible_use_of_a_component_does_not_spend_its_marker() {
    for (decl, users) in POSSIBLE {
        let public = decl.replace("fn ", "pub fn ");
        for user in *users {
            let code = format!("// qual:api\n{public}\n// qual:api\npub fn run() {{ {user} }}");
            let findings = analysed_as("src/lib.rs", &code).findings;
            assert!(findings.orphan_suppressions.is_empty(), "{decl} {user}");
        }
    }
}

#[test]
fn a_test_that_renders_a_component_touches_production() {
    let program =
        "#[function_component]\nfn Comp() {}\n#[function_component(Panel)]\nfn panel() {}\n\
                   fn main() { html! { <Comp /> <Panel /> }; }";
    for body in [
        "let v = html! { <Comp /> }; assert!(v);",
        "let r = yew::Renderer::<Comp>::new(); assert!(r);",
        "let v = html! { <Panel /> }; assert!(v);",
    ] {
        let code = format!("{program}\n#[test] fn unit() {{ {body} }}");
        let findings = analysed_as("src/main.rs", &code).findings;
        let mut tq = findings.test_quality.iter();
        assert!(!tq.any(|f| f.kind == TqFindingKind::NoSut), "{body}");
    }
}

/// Test bodies that only spell the component.
const SPELLS_THE_COMPONENT: &[&str] = &[
    "assert_eq!(stringify!(x as Comp), \"x as Comp\");",
    "let v = html! { <p>{ stringify!(<Comp />) }</p> }; assert!(v);",
    "assert_eq!(stringify!(Comp::new), \"Comp::new\");",
];

#[test]
fn a_test_that_only_spells_a_component_touches_nothing() {
    for decl in [
        "#[function_component]\nfn Comp() {}",
        "#[component(Comp)]\nfn build() {}",
    ] {
        for body in SPELLS_THE_COMPONENT {
            let program = format!("{decl}\nfn main() {{ html! {{ <Comp /> }}; }}");
            let code = format!("{program}\n#[test] fn unit() {{ {body} }}");
            let findings = analysed_as("src/main.rs", &code).findings;
            let tq = findings.test_quality.iter();
            let no_sut: Vec<_> = tq.filter(|f| f.kind == TqFindingKind::NoSut).collect();
            assert_eq!(no_sut.len(), 1, "{decl} {body}");
            let marked = format!(
                "{program}\n// qual:allow(test_quality, no_sut) reason: \"spelling only\"\n\
                 #[test] fn unit() {{ {body} }}"
            );
            let findings = analysed_as("src/main.rs", &marked).findings;
            assert!(findings.orphan_suppressions.is_empty(), "{decl} {body}");
        }
    }
}

#[test]
fn what_a_rendered_component_calls_is_reached_by_a_test_of_the_renderer() {
    for tag in ["<Comp {x} />", "<Comp {..x} />", "<Comp x={x} />"] {
        let code = format!(
            "fn Comp(x: u32) -> u32 {{ helper(x) }}\nfn helper(x: u32) -> u32 {{ x + 1 }}\n\
             pub fn App() -> u32 {{ let x = 1; view! {{ <div>{tag}</div> }}; 1 }}\n\
             fn main() {{ App(); }}\n#[test] fn renders() {{ assert_eq!(App(), 1); }}"
        );
        let findings = analysed_as("src/main.rs", &code).findings;
        let mut tq = findings.test_quality.iter();
        let untested = tq.any(|f| f.kind == TqFindingKind::Untested);
        assert!(!untested, "{tag}");
    }
}

/// The functions TQ-003 reports untested in `code`.
fn untested(code: &str) -> Vec<String> {
    let findings = analysed_as("src/main.rs", code).findings;
    let tq = findings.test_quality.into_iter();
    tq.filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.function_name)
        .collect()
}

#[test]
fn a_test_of_the_renderer_reaches_a_component_by_the_name_it_goes_by() {
    for (decl, tag) in [
        ("#[component]\nfn my_card() -> u8 { helper() }", "<MyCard/>"),
        (
            "#[component]\nfn my_card() -> u8 { helper() }",
            "<div>{ MyCard() }</div>",
        ),
        (
            "#[component(Comp)]\nfn build() -> u8 { helper() }",
            "<Comp/>",
        ),
        (
            "#[function_component(Comp)]\nfn build() -> u8 { helper() }",
            "<Comp {x}/>",
        ),
    ] {
        let code = format!(
            "fn helper() -> u8 {{ 1 }}\n{decl}\n\
             fn page() -> u8 {{ let x = 1; view! {{ {tag} }}; 1 }}\n\
             fn main() {{ page(); }}\n#[test] fn unit() {{ assert_eq!(page(), 1); }}"
        );
        assert_eq!(untested(&code), Vec::<String>::new(), "{decl}");
    }
}

#[test]
fn a_spelled_name_is_no_edge_to_what_it_names() {
    for body in [
        "let _ = stringify!(<Comp/>);",
        "let _ = stringify!(html! { <Comp/> });",
        "let _ = html! { <p>{ stringify!(<Comp/>) }</p> };",
        "let _ = dbg!(None::<std::fmt::Comp>);",
        "let Comp = 2; let _ = ext::take!(key: Comp);",
        "let _ = stringify!(key: Comp);",
        // Read as the Rust it is, not cut at the comma.
        "let _ = dbg!(Result::<std::fmt::Comp, u8>::Err(0));",
        "let _ = vec![Result::<std::fmt::Comp, u8>::Err(0)];",
        "let _ = html! { <p>{ format!(\"{:?}\", Result::<std::fmt::Comp, u8>::Err(0)) }</p> };",
        "let _ = html! { <p>{ stringify!(key: Comp) }</p> };",
    ] {
        let code = format!(
            "fn helper() -> u8 {{ 1 }}\nfn Comp() -> u8 {{ helper() }}\n\
             fn page() -> u8 {{ {body} 1 }}\n\
             fn main() {{ page(); Comp(); }}\n#[test] fn unit() {{ assert_eq!(page(), 1); }}"
        );
        assert!(untested(&code).contains(&"helper".to_string()), "{body}");
    }
}

#[test]
fn a_test_of_the_renderer_reaches_a_component_from_the_rust_in_its_markup() {
    for body in [
        "html! { <ul>{ for v.iter().map(|x| html! { <Comp {x} /> }) }</ul> };",
        "html! { <ul>{ for v.iter().map(|x| html! { <Comp x={x} /> }) }</ul> };",
        "html! { <p>{ match v { Some(x) => html! { <Comp {x}/> }, None => html! {} } }</p> };",
        "html! { <Wrap render={ move |x| html! { <Comp {x} /> } } /> };",
        "html! { <ul>{ vec![html! { <Comp x={x} /> }] }</ul> };",
        "emit(quote! { html! { <Comp {x} /> } });",
        "emit(quote! { html! { <Comp x={x} /> } });",
        "ext::stream! { fn row(x: u8) -> Html { html! { <Comp {x}/> } } yield_all(v, row) };",
        "ext::run! { static V: Html = html! { <Comp x=1/> }; let y = 1; y };",
        "ext::pick!(v, 1 => <Comp {x}/>, _ => <p/>);",
        "yew::ServerRenderer::<Comp>::new().render();",
        "yew::ServerRenderer::<crate::Comp>::new().render();",
    ] {
        let code = format!(
            "fn helper() -> u8 {{ 1 }}\n#[function_component]\nfn Comp() -> u8 {{ helper() }}\n\
             fn page(v: u8, x: u8) -> u8 {{ {body} 1 }}\n\
             fn main() {{ page(1, 1); }}\n#[test] fn unit() {{ assert_eq!(page(1, 1), 1); }}"
        );
        assert_eq!(untested(&code), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn a_tag_after_a_quotation_is_an_edge_by_whatever_name() {
    for user in [
        "html! { <Comp/> };",
        "html! { <Panel/> };",
        "html! { <nested::Root/> };",
        "Renderer::<Panel>::new();",
    ] {
        let code = format!(
            "use crate::Comp as Panel;\nmod nested {{ pub use crate::Panel as Root; }}\n\
             fn helper() -> u8 {{ 1 }}\n#[function_component]\nfn Comp() -> u8 {{ helper() }}\n\
             fn page() -> u8 {{ let _ = stringify!(x); {user} 1 }}\n\
             fn main() {{ page(); }}\n#[test] fn unit() {{ assert_eq!(page(), 1); }}"
        );
        assert_eq!(untested(&code), Vec::<String>::new(), "{user}");
    }
}

#[test]
fn a_component_in_a_signature_counts_as_rendered_known_limit() {
    // Nobody renders it here, so `helper` is untested and goes unreported: a
    // type is read the same wherever it stands.
    for (params, arg, body) in [
        ("_: Option<Comp>", "None", ""),
        ("", "", "let _: Option<Comp> = None;"),
    ] {
        let code = format!(
            "fn helper() -> u8 {{ 1 }}\n#[function_component]\nfn Comp() -> u8 {{ helper() }}\n\
             fn page({params}) -> u8 {{ {body} 1 }}\n\
             fn main() {{ page({arg}); html! {{ <Comp/> }}; }}\n\
             #[test] fn unit() {{ assert_eq!(page({arg}), 1); }}"
        );
        assert_eq!(untested(&code), Vec::<String>::new(), "{params} {body}");
    }
}

#[test]
fn what_a_router_or_a_write_may_call_needs_no_test_and_keeps_its_marker() {
    for code in [
        "MARK\n#[component]\npub fn Home() {}\n// qual:api\n#[derive(Routable)]\npub enum Route { Home {} }",
        "pub struct S;\nimpl S {\nMARK\npub fn write_fmt(&mut self, a: u8) {}\n}\n\
         // qual:api\npub fn run(s: &mut S) { write!(s, \"x\"); }",
    ] {
        assert_eq!(untested(&code.replace("MARK", "")), Vec::<String>::new(), "{code}");
        let marked = code.replace("MARK", "// qual:api");
        let stale = analysed_as("src/lib.rs", &marked).findings.orphan_suppressions;
        assert!(stale.is_empty(), "{marked}");
    }
}

#[test]
fn a_test_that_names_a_route_tests_no_page() {
    let code = "fn helper() {}\nfn Home() -> Element { helper(); page() }\n\
                #[derive(Routable)]\nenum Route { #[route(\"/\")] Home {} }\n\
                fn main() { launch(); }\nfn launch() { Route::default().render(); }\n\
                #[test] fn unit() { assert_eq!(\"/\".parse(), Ok(Route::Home {})); }";
    assert_eq!(untested(code), ["helper", "launch"]);
}
