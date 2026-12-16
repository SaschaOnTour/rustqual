use super::*;

#[test]
fn a_name_in_a_field_type_counts() {
    assert!(refs("struct Holder { inner: Inner }").contains("Inner"));
}

#[test]
fn a_name_in_an_expression_path_counts() {
    assert!(refs("fn f() { let _ = Config::default(); }").contains("Config"));
}

#[test]
fn a_name_in_a_pattern_counts() {
    assert!(refs("fn f(v: u8) { match v { Kind::A => {} _ => {} } }").contains("Kind"));
}

#[test]
fn a_name_in_a_macro_body_counts() {
    // syn hands a macro body over as an opaque token stream, so an AST walk
    // alone sees nothing here — the single blind spot that would produce false
    // findings for macro-driven code.
    let set = refs("fn f() { let _ = vec![Widget::new()]; }");
    assert!(
        set.contains("Widget"),
        "macro token idents must count: {set:?}"
    );
}

#[test]
fn a_name_in_a_nested_macro_group_counts() {
    let set = refs("fn f() { html! { div { Component { x: 1 } } } }");
    assert!(set.contains("Component"), "nested groups too: {set:?}");
}

#[test]
fn a_declaration_is_not_a_use_of_itself() {
    // Otherwise nothing is ever dead.
    assert!(!refs("struct Lonely;").contains("Lonely"));
    assert!(!refs("enum Lonely { A }").contains("Lonely"));
    assert!(!refs("type Lonely = u8;").contains("Lonely"));
    assert!(!refs("const LONELY: u8 = 1;").contains("LONELY"));
    assert!(!refs("static LONELY: u8 = 1;").contains("LONELY"));
}

#[test]
fn an_impl_self_type_is_not_a_use() {
    // A type that only carries its own methods keeps nothing alive — the same
    // verdict rustc reaches with "never constructed".
    assert!(!refs("struct Lonely; impl Lonely { fn m(&self) {} }").contains("Lonely"));
    assert!(
        !refs("struct Lonely; impl Default for Lonely { fn default() -> Self { Lonely } }")
            .contains("Lonely"),
        "a type constructing itself in its own impl is not someone else using it"
    );
}

#[test]
fn a_declaration_naming_itself_is_not_a_use_either() {
    // This set feeds the marker check, which asks whether production *refers*
    // to a declaration. A type naming itself is not somebody else using it, so
    // a `qual:api` on a self-referential type must not read as spent — the
    // marker is doing its job precisely because nothing else names the type.
    assert!(!refs("struct Node { next: Option<Box<Node>> }").contains("Node"));
    assert!(refs("struct Node { next: Option<Box<Node>> }").contains("Box"));
}

#[test]
fn the_trait_of_a_trait_impl_is_a_use() {
    assert!(refs("struct S; impl Marker for S {}").contains("Marker"));
}

#[test]
fn generic_arguments_of_an_impl_self_type_are_uses() {
    // `impl Wrapper<Inner>` really does use `Inner`; only the type carrying the
    // methods is exempt.
    let set = refs("impl Wrapper<Inner> { fn m(&self) {} }");
    assert!(set.contains("Inner"), "generic argument is a use: {set:?}");
    assert!(!set.contains("Wrapper"));
}

#[test]
fn the_module_prefix_of_an_impl_self_type_is_a_use() {
    // Only the final segment names the type being implemented; skipping more
    // than that would drop real references.
    let set = refs("impl inner::Thing { fn m(&self) {} }");
    assert!(set.contains("inner"));
    assert!(!set.contains("Thing"));
}

#[test]
fn declarations_still_contribute_their_own_generics_and_attributes() {
    let set = refs("#[derive(Serialize)]\nstruct S<T: Bound> { t: T }");
    assert!(set.contains("Bound"), "generic bounds are uses: {set:?}");
    assert!(set.contains("Serialize"), "derive names are uses: {set:?}");
}
