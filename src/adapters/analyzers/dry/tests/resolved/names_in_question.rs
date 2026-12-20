//! A use the index does not show is read the way Rust reads it.

use super::{verdict, Verdict};

const FREE: &str = "pub fn ‹+len@b›() {}";
const OPS: &str = "pub struct ‹+Ops=Ops#@a› { ‹+len=Ops#len.@a›: fn() } use b::‹len@b›;";

/// `OPS` is the literal. Is a use of `len` still possible?
const SHORTHAND: [(&str, bool); 28] = [
    ("let ‹+len=› = 1; let x = OPS;", false),
    ("let x = OPS; let ‹+len=› = 1;", true),
    ("{ let ‹+len=› = 1; } let x = OPS;", true),
    ("let c = |‹+len=›: u8| ‹len=›; let x = OPS;", true),
    ("let c = |‹+len=›: fn()| OPS;", false),
    ("fn f(‹+len=›: u8) {} let x = OPS;", true),
    ("impl X { fn f(‹+len=›: u8) {} } let x = OPS;", true),
    ("let ‹+len=› = 1; fn f() { OPS; }", true),
    ("match y { ‹+len=› => {} } let x = OPS;", true),
    ("for ‹+len=› in y { let x = OPS; }", false),
    ("let x = vec![OPS]; let ‹+len=› = 1;", true),
    ("let ‹+len=› = 1; let x = vec![OPS];", false),
    // One build may have the local, another not.
    ("#[cfg(x)] let ‹+len=› = 1; let x = OPS;", true),
    (
        "#[cfg(x)] let ‹+len=› = 1; #[cfg(not(x))] let ‹+len=› = 2; let x = OPS;",
        false,
    ),
    (
        "{ #[cfg(x)] let ‹+len=› = 1; } #[cfg(x)] let ‹+len=› = 2; let x = OPS;",
        true,
    ),
    // A name is bound behind what it gets.
    ("let ‹+len=› = OPS;", true),
    ("let ‹+len=› = { let x = OPS; x };", true),
    ("let ‹+len=› = 1 else { OPS; };", true),
    ("if let Some(‹+len=›) = y { OPS; }", false),
    ("if let Some(‹+len=›) = y && go(OPS) {}", false),
    ("if let Some(‹+len=›) = y {} else { OPS; }", true),
    ("if let Some(‹+len=›) = (OPS) {}", true),
    ("while let Some(‹+len=›) = y { OPS; }", false),
    ("for ‹+len=› in (OPS) {}", true),
    ("while let Some(‹+len=›) = y {} let x = OPS;", true),
    ("for ‹+len=› in y {} let x = OPS;", true),
    ("for x in y { let ‹+len=› = 1; OPS; }", false),
    (
        "if y { let ‹+len=› = 1; OPS; } else { let ‹+len=› = 1; OPS; }",
        false,
    ),
];

#[test]
fn a_field_in_shorthand_takes_a_local_only_where_there_is_one() {
    for (body, is_open) in SHORTHAND {
        let body = body.replace("OPS", "Ops { ‹len=Ops#len.@a› }");
        let a = format!("{OPS} pub fn ‹+run@a›() {{ {body} }}");
        let expected = match is_open {
            true => Verdict::Unclear,
            false => Verdict::Nobody,
        };
        assert_eq!(verdict("len", FREE, &a), expected, "{body}");
    }
}

#[test]
fn a_parameter_of_a_trait_method_is_a_local() {
    let a =
        format!("{OPS} trait Make {{ fn make(‹+len=›: fn()) {{ Ops {{ ‹len=Ops#len.@a› }}; }} }}");
    assert_eq!(verdict("len", FREE, &a), Verdict::Nobody);
}

#[test]
fn a_text_can_show_a_type_without_fields() {
    let unit = "#[derive(Debug)] pub struct ‹+Unit=Unit#@b›;";
    let of = |text: &str| format!("pub fn ‹+run@a›() {{ println!(\"{{{text}:?}}\") }}");
    assert_eq!(verdict("Unit", unit, &of("Unit")), Verdict::Unclear);
    assert_eq!(verdict("Unit", unit, &of("Other")), Verdict::Nobody);
}

#[test]
fn a_variant_stands_for_its_enum() {
    let kind = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b›, ‹+Z=Kind#Z#@b› }";
    for (a, expected) in [
        (
            "use b::‹Kind=Kind#@b›::‹Y=Kind#Y#@b›; macro_rules! m { () => { Y } }",
            Verdict::Unclear,
        ),
        (
            "use b::‹Kind=Kind#@b›::{‹Y=Kind#Y#@b›, ‹Z=Kind#Z#@b›}; macro_rules! m { () => { Y } }",
            Verdict::Unclear,
        ),
        (
            "use b::‹Kind=Kind#@b›::‹Y=Kind#Y#@b› as Alias; macro_rules! m { () => { Alias } }",
            Verdict::Unclear,
        ),
        (
            "use b::‹Kind=Kind#@b›::*; macro_rules! m { () => { Y } }",
            Verdict::Unclear,
        ),
        (
            "use b::‹Kind=Kind#@b›::‹Y=Kind#Y#@b›; macro_rules! m { () => { X } }",
            Verdict::Nobody,
        ),
        (
            "use c::Other::Y; macro_rules! m { () => { Y } }",
            Verdict::Nobody,
        ),
    ] {
        assert_eq!(verdict("Kind", kind, a), expected, "{a}");
    }
}

#[test]
fn nothing_is_called_through_a_variant() {
    let kind = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b› }";
    let of_kind = "impl Kind { pub fn ‹+len=impl#[Kind]len().@b›() {} }";
    let of_y = "impl Y { pub fn ‹+len=impl#[Y]len().@b›() {} }";
    let uses = ["*;", "‹Y=Kind#Y#@b›;"].map(|of| format!("use b::‹Kind=Kind#@b›::{of}"));
    for (name, b, around, expected) in [
        ("len", of_kind, "Y", Verdict::Nobody),
        ("len", of_kind, "Kind", Verdict::Unclear),
        ("len", of_y, "Kind", Verdict::Nobody),
        ("len", of_y, "Y", Verdict::Unclear),
        ("Kind", kind, "Y", Verdict::Nobody),
        ("Kind", kind, "m::Y", Verdict::Nobody),
    ] {
        for import in &uses {
            let a = format!("{import} macro_rules! m {{ () => {{ {around}::len() }} }}");
            assert_eq!(verdict(name, b, &a), expected, "{b}\n{a}");
        }
    }
}

#[test]
fn an_enum_does_not_keep_itself_by_its_variants() {
    let declared = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b› }";
    let import = "fn name() { use ‹Kind=Kind#@b›::*; }";
    let own = format!("{declared} impl Show for ‹Kind=Kind#@b› {{ {import} }}");
    let other = format!("{declared} impl Show for X {{ {import} }}");
    let a = "macro_rules! m { () => { Y } }";
    assert_eq!(verdict("Kind", &own, a), Verdict::Nobody);
    assert_eq!(verdict("Kind", &other, a), Verdict::Unclear);
}

#[test]
fn a_module_may_export_a_variant() {
    let b = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b› }";
    let user = "macro_rules! mk { () => { $crate::m::Y } }";
    for (import, expected) in [
        (
            "pub use b::‹Kind=Kind#@b›::‹Y=Kind#Y#@b›;",
            Verdict::Unclear,
        ),
        ("pub use b::‹Kind=Kind#@b›::*;", Verdict::Unclear),
        ("use b::‹Kind=Kind#@b›::*;", Verdict::Nobody),
    ] {
        let a = format!("pub mod ‹+m=m/@a› {{ {import} }} {user}");
        assert_eq!(verdict("Kind", b, &a), expected, "{import}");
    }
}

#[test]
fn an_enum_may_go_by_a_name_in_small_letters() {
    let b = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b› }";
    let a = "use b::‹Kind=Kind#@b› as ‹k=Kind#@b›; use ‹k=Kind#@b›::‹Y=Kind#Y#@b›; macro_rules! m { () => { Y } }";
    assert_eq!(verdict("Kind", b, a), Verdict::Unclear);
}

#[test]
fn a_macro_may_write_the_other_name() {
    let b = "impl T { pub fn ‹+len=impl#[T]len().@b›() {} }";
    for item in ["use b::T as B;", "pub type B = T;"] {
        let a = format!(
            "macro_rules! alias {{ () => {{ {item} }} }} macro_rules! m {{ () => {{ B::len() }} }}"
        );
        assert_eq!(verdict("len", b, &a), Verdict::Unclear, "{item}");
    }
}

#[test]
fn a_glob_may_import_the_variants_by_another_name_of_the_enum() {
    let b = "pub enum ‹+Kind=Kind#@b› { ‹+Y=Kind#Y#@b› }";
    let a =
        "use b::‹Kind=Kind#@b› as ‹K=Kind#@b›; use ‹K=Kind#@b›::*; macro_rules! m { () => { Y } }";
    assert_eq!(verdict("Kind", b, a), Verdict::Unclear);
}

#[test]
fn the_type_of_an_impl_is_the_last_name_of_its_path() {
    for (of, call, expected) in [
        ("`m::T`", "m::T", Verdict::Unclear),
        ("`m::T`", "m", Verdict::Nobody),
        ("`crate::m::T`", "crate::m::T", Verdict::Unclear),
        ("`m::T<u8>`", "m::T::<u8>", Verdict::Unclear),
        ("`T<Vec<u8>>`", "T", Verdict::Unclear),
        ("`&'a T`", "T", Verdict::Unclear),
        ("`T<[u8]>`][`Make<u8>`", "T", Verdict::Unclear),
        ("T][`From<Other>`", "T", Verdict::Unclear),
        ("T][`From<Other>`", "Other", Verdict::Nobody),
        ("`r#T`", "T", Verdict::Unclear),
        ("T", "r#T", Verdict::Unclear),
    ] {
        let b = format!("impl m::T {{ pub fn ‹+len=impl#[{of}]len().@b›() {{}} }}");
        let a = format!("macro_rules! m {{ () => {{ {call}::len() }} }}");
        assert_eq!(verdict("len", &b, &a), expected, "{of} {call}");
    }
}

#[test]
fn another_name_is_followed_from_either_side() {
    let of = |ty: &str| format!("impl {ty} {{ pub fn ‹+len=impl#[{ty}]len().@b›() {{}} }}");
    for (ty, import, call, expected) in [
        ("B", "use c::A as B;", "A", Verdict::Unclear),
        ("B", "type B = A;", "A", Verdict::Unclear),
        ("B", "use c::A as B; use c::A as C;", "C", Verdict::Unclear),
        ("T", "use b::T as x;", "x", Verdict::Unclear),
        ("T", "type x = T;", "x", Verdict::Unclear),
        ("T", "use b::T as r#U;", "r#U", Verdict::Unclear),
        ("x", "", "x", Verdict::Unclear),
        ("T", "use b::T as x;", "y", Verdict::Nobody),
        ("T", "use c::x::{self as y};", "y", Verdict::Nobody),
        ("T", "use b::T::{self as Y};", "Y", Verdict::Unclear),
        ("T", "use self as y;", "y", Verdict::Nobody),
        // That `B` is a parameter elsewhere does not make it any type.
        ("B", "fn f<B: Make>() {}", "A", Verdict::Nobody),
    ] {
        let a = format!("{import} macro_rules! m {{ () => {{ {call}::len() }} }}");
        assert_eq!(verdict("len", &of(ty), &a), expected, "{import} {call}");
    }
}

#[test]
fn a_module_may_have_a_capital_letter() {
    let b = "pub mod Stuff { pub fn ‹+len=Stuff/len().@b›() {} }";
    for (call, expected) in [
        ("Stuff::len()", Verdict::Unclear),
        ("Other::len()", Verdict::Nobody),
    ] {
        let a = format!("macro_rules! m {{ () => {{ {call} }} }}");
        assert_eq!(verdict("len", b, &a), expected, "{call}");
    }
}

#[test]
fn a_module_with_a_capital_letter_may_go_by_another_name() {
    let b = "pub mod Stuff { pub fn ‹+len=Stuff/len().@b›() {} }";
    for import in ["use b::Stuff::{self as More};", "use b::Stuff as More;"] {
        let a = format!("{import} macro_rules! m {{ () => {{ More::len() }} }}");
        assert_eq!(verdict("len", b, &a), Verdict::Unclear, "{import}");
    }
}

#[test]
fn an_example_uses_what_its_texts_show() {
    let b = "pub const ‹+LEN=LEN.@b›: u8 = 1;";
    for (line, expected) in [
        ("format!(\"{LEN}\");", Verdict::Unclear),
        ("assert_eq!(format!(\"{LEN}\"),", Verdict::Unclear),
        ("b::r#LEN;", Verdict::Unclear),
        ("format!(\"LEN\");", Verdict::Nobody),
        ("go(\"a\\\"b\", LEN);", Verdict::Unclear),
        ("go('\"', LEN);", Verdict::Unclear),
    ] {
        let a = format!("/// ```\n/// {line}\n/// ```\npub fn ‹+run@a›() {{}}");
        assert_eq!(verdict("LEN", b, &a), expected, "{line}");
    }
}

#[test]
fn a_test_handed_to_a_macro_is_test_code() {
    let of = |test: &str| format!("make!({test} fn ‹+t@a›() {{ b::‹len@b›(); }});");
    assert_eq!(verdict("len", FREE, &of("#[test]")), Verdict::Tests);
    assert_eq!(verdict("len", FREE, &of("#[cfg(test)]")), Verdict::Tests);
    assert_eq!(verdict("len", FREE, &of("")), Verdict::Production);
}

#[test]
fn a_use_by_another_name_is_explained() {
    let of = |name: &str| {
        format!("use b::{{one::‹len=one/len().@b› as ‹go=one/len().@b›}}; pub fn ‹+run@a›() {{ ‹{name}=one/len().@b›() }}")
    };
    let two = "pub mod two { pub fn ‹+len=two/len().@b›() {} }\npub mod one { pub fn ‹+len=one/len().@b›() {} }";
    assert_eq!(verdict("len", two, &of("go")), Verdict::Nobody);
    assert_eq!(verdict("len", two, &of("len")), Verdict::Nobody);
}

#[test]
fn a_symbol_of_another_name_explains_nothing() {
    let a = |symbol: &str| format!("pub fn ‹+run@a›() {{ ‹len={symbol}› }}");
    assert_eq!(verdict("len", FREE, &a("len().@core")), Verdict::Nobody);
    assert_eq!(
        verdict("len", FREE, &a("overlen().@core")),
        Verdict::Unclear
    );
}
