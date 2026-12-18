//! A component name serves only the build that compiles it: a test module, a
//! test function, a test import or a `cfg_attr(test, …)` names no type of a
//! production build.

use super::component_names::kinds;
use super::components::dead;

/// A program whose production `Stat` is an imported struct, with `extra`.
fn with_stat(extra: &str) -> String {
    format!(
        "mod m {{ pub struct stat {{ pub x: u8 }} }}\nuse m::stat as Stat;\nfn stat() {{}}\n\
         #[function_component]\nfn Real() {{}}\n\
         fn main() {{ html! {{ <Real/> }}; let _: Option<Stat> = None; }}\n{extra}"
    )
}

#[test]
fn a_test_alias_or_component_names_no_production_type() {
    for extra in [
        "#[cfg(test)]\nmod t { use crate::Real as Stat; }",
        "#[test]\nfn u() { use crate::Real as Stat; }",
        "#[test]\nfn u() { #[function_component(Stat)]\nfn build() {} }",
        "#[cfg_attr(test, function_component(Stat))]\nfn build() {}",
    ] {
        let found = dead(&with_stat(extra));
        assert!(
            found.iter().any(|name| name == "stat"),
            "{extra}: {found:?}"
        );
    }
}

#[test]
fn a_component_name_given_for_tests_serves_tests() {
    let code = "#[cfg_attr(test, function_component(Comp))]\nfn create() {}\nfn main() {}\n\
                #[test]\nfn u() { html! { <Comp/> }; }";
    let expected = ("create".to_string(), "TestOnly".to_string());
    assert_eq!(kinds(code), [expected]);
}

#[test]
fn a_name_serves_the_builds_its_attribute_is_in() {
    let used_by_build = "#[cfg_attr(test, function_component(Comp))]\nfn build() { used(); }\n\
                         fn used() {}\nfn main() { build(); }";
    let both = "#[cfg_attr(test, component)]\n#[cfg_attr(not(test), function_component)]\n\
                fn Comp() {}\nfn main() { yew::Renderer::<Comp>::new(); }";
    for (code, expected) in [
        (
            "#[cfg_attr(test, function_component(Comp))]\nfn build() {}\n\
             fn main() { html! { <Comp/> }; }",
            Some(("build", "Uncalled")),
        ),
        (
            "#[cfg_attr(test, function_component)]\nfn Comp() {}\n\
             fn main() { let _: Option<m::Comp> = None; }",
            Some(("Comp", "Uncalled")),
        ),
        (
            "#[function_component]\nfn Inner() {}\nuse crate::Inner as Comp;\nfn main() {}\n\
             #[test]\nfn u() { yew::Renderer::<Comp>::new(); }",
            Some(("Inner", "TestOnly")),
        ),
        // The name ends with its attribute: the body is production code.
        (used_by_build, None),
        (both, None),
    ] {
        let expected = expected.map(|(name, kind)| (name.to_string(), kind.to_string()));
        assert_eq!(kinds(code), Vec::from_iter(expected), "{code}");
    }
}

#[test]
fn an_alias_in_a_test_block_names_a_production_type_known_limit() {
    let code = "#[function_component]\nfn Real() {}\nmod m { pub struct stat; }\n\
                use m::stat as Stat;\nfn stat() {}\nfn main() { html! { <Real/> }; \
                let _: Option<Stat> = None; #[cfg(test)] { use crate::Real as Stat; } }";
    assert_eq!(kinds(code), []);
}
