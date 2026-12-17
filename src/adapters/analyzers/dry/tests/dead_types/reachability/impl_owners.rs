use super::*;

#[test]
fn an_impl_on_a_type_from_outside_the_workspace_roots_its_references() {
    // Extension traits on foreign types are ordinary Rust. The self type is not
    // a declaration this check judges, so nothing could ever mark it live —
    // attributing the body to it would report everything the impl names as
    // dead, which is the expensive mistake, not a missed finding.
    let code = "trait Ext { fn go(&self); }\nstruct Helper;\n\
                impl Ext for Vec<u8> { fn go(&self) { let _ = Helper; } }";
    assert!(names(code).is_empty(), "{:?}", detect(code));
}

#[test]
fn a_blanket_impl_roots_its_references() {
    // The self type is a generic parameter, so no declaration owns the body.
    let code = "trait Ext { fn go(&self); }\nstruct Helper;\n\
                impl<T> Ext for T { fn go(&self) { let _ = Helper; } }";
    assert!(names(code).is_empty(), "{:?}", detect(code));
}

#[test]
fn a_blanket_impl_parameter_shadowing_a_real_type_still_roots() {
    // The case the previous test does *not* reach: `T` is not a declared name
    // either way, so it is rooted for being unknown. A parameter named like a
    // real declaration is only rooted because the impl's own generics are
    // consulted — without that, everything this body names would hang on a
    // verdict about the wrong `Item` and be reported as deletable.
    let code = "struct Item;\ntrait Ext { fn go(&self); }\nstruct Helper;\n\
                impl<Item> Ext for Item { fn go(&self) { let _ = Helper; } }";
    let found = names(code);
    assert!(!found.contains(&"Helper".to_string()), "{found:?}");
}

#[test]
fn a_qualified_impl_self_type_still_owns_its_body() {
    // Real code writes `impl crate::domain::Config`, not `impl Config`. Only
    // the last segment names the type, so the owner has to be read from there
    // or a whole codebase's impls would be rooted and find nothing.
    let found = names(
        "struct Config; struct Helper;\n\
         impl crate::Config { fn m(&self) { let _ = Helper; } }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_type_named_only_by_a_trait_is_alive() {
    // A trait is not a candidate — DRY-006 deliberately does not judge traits —
    // so what one names is rooted, not owned. Treating a trait as an owner
    // would make every type in a trait signature depend on a verdict the check
    // never reaches.
    assert!(names("struct Payload; trait Sink { fn take(&self, p: Payload); }").is_empty());
}

#[test]
fn an_impl_on_a_foreign_type_is_not_owned_by_a_colliding_local_name() {
    // `impl Ext for foreign::Entry` says nothing about the local `Entry`.
    // Reading only the last path segment tied the body to a dead local
    // declaration, so a plainly used type was reported as deletable. The same
    // conflation the SRP owner key already refuses to make for absolute paths.
    let code = "struct Entry { n: u32 }\npub trait Ext { fn go(&self); }\npub struct Helper;\n\
                impl Ext for foreign::Entry { fn go(&self) { let _ = Helper; } }";
    let found = names(code);
    assert!(!found.contains(&"Helper".to_string()), "{found:?}");
}

#[test]
fn an_impl_reached_through_the_crate_root_is_still_owned() {
    // The counterpart: `crate::`, `self::` and `super::` name this crate, so
    // the last segment really is the local declaration. Rooting those too would
    // give up on how a large part of any codebase writes its impls.
    let found = names(
        "struct Config; struct Helper;\n\
         impl crate::Config { fn m(&self) { let _ = Helper; } }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn an_impl_on_a_type_alias_does_not_own_the_body() {
    // An inherent impl on an alias attaches to the aliased type; whether the
    // alias itself is used is a different question, and answering the first
    // with the second reported what the methods name as dead.
    let code = "pub struct Foo;\ntype Alias = Foo;\npub struct Helper;\n\
                impl Alias { pub fn helper(&self) -> Helper { Helper } }\n\
                pub fn use_foo() -> Foo { Foo }";
    let found = names(code);
    assert!(!found.contains(&"Helper".to_string()), "{found:?}");
}
