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
];

#[test]
fn a_test_that_only_spells_a_component_touches_nothing() {
    for body in SPELLS_THE_COMPONENT {
        let program = "#[function_component]\nfn Comp() {}\nfn main() { html! { <Comp /> }; }";
        let code = format!("{program}\n#[test] fn unit() {{ {body} }}");
        let findings = analysed_as("src/main.rs", &code).findings;
        let tq = findings.test_quality.iter();
        let no_sut: Vec<_> = tq.filter(|f| f.kind == TqFindingKind::NoSut).collect();
        assert_eq!(no_sut.len(), 1, "{body}");
        let marked = format!(
            "{program}\n// qual:allow(test_quality, no_sut) reason: \"spelling only\"\n\
             #[test] fn unit() {{ {body} }}"
        );
        let findings = analysed_as("src/main.rs", &marked).findings;
        assert!(findings.orphan_suppressions.is_empty(), "{body}");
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
