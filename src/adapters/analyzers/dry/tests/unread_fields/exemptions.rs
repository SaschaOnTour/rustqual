//! Fields someone reads without naming them, and those that are excused.

use super::reported;

/// Whether `S.x`, as declared here, is reported. `S` is in use.
fn is_reported(attributes: &str, field: &str) -> bool {
    let code = format!(
        "{attributes}\npub struct S {{\n{field},\npub y: u8 }}\n\
         pub fn run(s: S) {{ s.y; }}"
    );
    let found = reported(&code);
    let expected = ["unread S.x", "unread S._x"];
    assert!(
        found.iter().all(|f| expected.contains(&f.as_str())),
        "{found:?}"
    );
    !found.is_empty()
}

#[test]
fn a_derive_may_read_every_field() {
    for (derives, is_quiet) in [
        ("Debug, Clone, Copy, Default, Eq", false),
        ("Deserialize", false),
        ("clap::Parser", false),
        ("Serialize", true),
        ("serde::Serialize, Deserialize", true),
        ("Hash", true),
        ("PartialOrd, Ord", true),
        ("Unknown", true),
        // sqlx writes the fields of one out when it is bound to a query.
        ("sqlx::Type", true),
        // Only with an index can it be told whether anything compares it.
        ("PartialEq", true),
    ] {
        let attributes = format!("#[derive({derives})]");
        assert_eq!(
            !is_reported(&attributes, "pub x: u8"),
            is_quiet,
            "{derives}"
        );
    }
    assert!(!is_reported(
        "#[cfg_attr(feature = \"a\", derive(Serialize))]",
        "pub x: u8"
    ));
    assert!(is_reported(
        "#[cfg_attr(test, derive(PartialEq))]",
        "pub x: u8"
    ));
}

/// What it puts in place of the type is not in sight.
#[test]
fn an_attribute_macro_may_read_every_field() {
    for (attribute, is_quiet) in [
        ("#[elem]", true),
        ("#[typst_macros::elem(scope)]", true),
        ("#[cfg_attr(feature = \"a\", pyclass)]", true),
        ("#[must_use]", false),
        ("#[non_exhaustive]", false),
        ("#[rustfmt::skip]", false),
        ("#[cfg(unix)]", false),
        ("#[cfg_attr(test, pyclass)]", false),
        ("#[serde_with::serde_as] #[derive(Deserialize)]", false),
        (
            "#[derive(Deserialize)] #[serde(deny_unknown_fields)]",
            false,
        ),
        ("#[derive(Parser)] #[command(version)]", false),
        ("#[derive(Debug, Elem)] #[elem(scope)]", true),
    ] {
        assert_eq!(
            !is_reported(attribute, "pub x: u8"),
            is_quiet,
            "{attribute}"
        );
    }
}

/// What the compiler reads says nothing about the fields.
#[test]
fn one_named_like_a_word_of_the_compiler_is_not_either() {
    for (attribute, name) in [
        ("#[repr(align(8))]", "align"),
        ("#[allow(unused_variables)]", "unused_variables"),
        ("#[cfg_attr(feature = \"a\", derive(Debug))]", "feature"),
        ("#[cfg_attr(test, derive(Debug))]", "test"),
    ] {
        let code = format!("{attribute} pub struct S {{ {name}: u8 }} pub fn run(_: S) {{}}");
        assert_eq!(reported(&code), [format!("unread S.{name}")], "{attribute}");
    }
}

/// `long` and `default` are words of the attributes here.
#[test]
fn a_field_named_like_an_option_is_not_read_by_it() {
    let code = "#[derive(Parser)] pub struct Args { #[arg(long)] long: bool }\n\
                #[derive(Deserialize)] pub struct Config { #[serde(default)] default: bool }\n\
                pub fn run(_: Args, _: Config) {}";
    assert_eq!(
        reported(code),
        ["unread Args.long", "unread Config.default"]
    );
}

#[test]
fn what_serde_skips_it_does_not_write_out() {
    let with = |field: &str| is_reported("#[derive(Serialize)]", field);
    assert!(with("#[serde(skip)] pub x: u8"));
    assert!(with("#[serde(skip_serializing)] pub x: u8"));
    assert!(!with("#[serde(skip_deserializing)] pub x: u8"));
    // Some build writes it out.
    assert!(!with(
        "#[cfg_attr(feature = \"a\", serde(skip_serializing))] pub x: u8"
    ));
    let optional = |condition: &str| {
        let field = format!("#[cfg_attr({condition}, serde(skip))] pub x: u8");
        is_reported("#[cfg_attr(feature = \"a\", derive(Serialize))]", &field)
    };
    assert!(optional("feature = \"a\""));
    assert!(!optional("feature = \"b\""));
    assert!(is_reported(
        "#[cfg_attr(feature = \"a\", derive(Serialize))]",
        "#[serde(skip)] pub x: u8"
    ));
    let code = "#[derive(Serialize)] pub enum E { #[serde(skip)] A { x: u8 }, B { x: u8 } }\n\
                pub fn run() -> [E; 2] { [E::A { x: 1 }, E::B { x: 1 }] }";
    assert_eq!(reported(code), ["unread E::A.x"]);
    assert!(!with(
        "#[serde(skip_serializing_if = \"Option::is_none\")] pub x: u8"
    ));
}

#[test]
fn the_text_of_an_error_reads_its_fields() {
    let code = |error: &str, field: &str| {
        format!(
            "#[derive(Debug, Error)] pub enum E {{ {error} A {{ {field} }} }}\n\
             pub fn run() -> E {{ E::A {{ x: 1 }} }}"
        )
    };
    for (error, field) in [
        ("#[error(\"no {x}\")]", "x: u8"),
        ("#[error(\"no {x:?}\")]", "x: u8"),
        ("#[error(\"no {}\", .x.display())]", "x: u8"),
        ("#[error(\"no {}\", x.display())]", "x: u8"),
        ("#[error(\"no {}\", show(&x))]", "x: u8"),
        ("#[error(\"no\")]", "#[source] x: u8"),
        ("#[error(transparent)]", "#[from] x: u8"),
        ("#[error(transparent)]", "x: u8"),
        ("#[error(fmt = show)]", "x: u8"),
        ("#[error(\"no {type}\")]", "r#type: u8"),
    ] {
        assert!(reported(&code(error, field)).is_empty(), "{error} {field}");
    }
    // Here `x` is a word of the attribute's own.
    assert_eq!(
        reported(&code("#[value(x = \"a\")]", "x: u8")),
        ["unread E::A.x"]
    );
    assert_eq!(
        reported(&code("#[error(\"no\")]", "x: u8")),
        ["unread E::A.x"]
    );
    let config =
        "pub struct Config { pub source: u8 } pub fn run() -> Config { Config { source: 1 } }";
    assert_eq!(reported(config), ["unread Config.source"]);
    let source = "#[derive(Error)] #[error(\"no\")] pub struct E { source: Io }\n\
                  pub fn run() -> E { E { source: io() } }";
    assert!(reported(source).is_empty());
}

#[test]
fn another_type_s_error_text_reads_nothing_here() {
    let code = "#[derive(Error)] #[error(\"{}\", .x.display())] pub struct E { x: u8 }\n\
                pub struct S { pub x: u8 } pub fn run() -> (S, E) { (S { x: 1 }, E { x: 1 }) }";
    assert_eq!(reported(code), ["unread S.x"]);
}

#[test]
fn what_is_excused_is_not_reported() {
    for (attributes, field) in [
        ("#[allow(dead_code)]", "pub x: u8"),
        ("", "#[allow(dead_code)] pub x: u8"),
        ("// qual:api", "pub x: u8"),
        ("", "// qual:api\npub x: u8"),
        ("", "pub _x: u8"),
        ("", "pub r#_x: u8"),
        ("", "pub x: PhantomData<u8>"),
        ("", "pub x: std::marker::PhantomData<u8>"),
        ("", "pub x: (PhantomData<u8>, PhantomData<u16>)"),
        ("", "pub x: [PhantomData<u8>; 2]"),
        ("#[repr(C)]", "pub x: u8"),
        ("#[repr(transparent)]", "pub x: u8"),
        ("#[derive(Debug)]", "#[debug(\"{x}\")] pub x: u8"),
    ] {
        assert!(!is_reported(attributes, field), "{attributes} {field}");
    }
    assert!(is_reported("", "pub x: u8"));
    assert!(is_reported("#[repr(align(8))]", "pub x: u8"));
    let code = "pub enum E { #[allow(dead_code)] A { x: u8 }, B { x: u8 } }\n\
                pub fn run() -> [E; 2] { [E::A { x: 1 }, E::B { x: 1 }] }";
    assert_eq!(reported(code), ["unread E::B.x"]);
}

/// Such a field says something about its type; there is nothing to read.
#[test]
fn a_field_without_a_value_is_not_reported() {
    let code = |ty: &str| {
        format!(
            "pub struct Token;\npub struct Full(u8);\n\
             mod other {{ pub struct Full; }}\n\
             pub enum Kind {{ A, B }}\npub struct S {{ x: {ty} }}\n\
             pub fn run(x: {ty}) -> S {{ S {{ x }} }}"
        )
    };
    for ty in ["()", "Token", "crate::Token"] {
        assert!(reported(&code(ty)).is_empty(), "{ty}");
    }
    for ty in [
        "Full",
        "Kind",
        "Option<Token>",
        "(Token, u8)",
        "(PhantomData<u8>, u8)",
    ] {
        assert_eq!(reported(&code(ty)), ["unread S.x"], "{ty}");
    }
}

#[test]
fn a_test_helper_may_serve_the_tests_but_not_nobody() {
    let code = |marker: &str, test: &str| {
        format!(
            "{marker}\npub struct S {{ pub x: u8 }}\npub fn run() -> S {{ S {{ x: 1 }} }}\n\
             #[cfg(test)] mod tests {{ #[test] fn t() {{ {test} }} }}"
        )
    };
    let marker = "// qual:test_helper";
    assert!(reported(&code(marker, "super::run().x;")).is_empty());
    assert_eq!(reported(&code(marker, "super::run();")), ["unread S.x"]);
}

#[test]
fn a_type_that_is_dead_itself_is_reported_once() {
    assert!(reported("pub struct S { pub x: u8 }").is_empty());
    assert!(reported("pub struct S {\n    pub x: u8,\n}").is_empty());
}

#[test]
fn test_code_is_judged_but_never_test_only() {
    // A field a test fills and nothing reads is dead; one the tests read is
    // what it is there for.
    let code = "#[cfg(test)] mod tests { struct S { x: u8, y: u8 } \
                #[test] fn t() { let s = S { x: 1, y: 2 }; assert_eq!(s.y, 2); } }";
    assert_eq!(reported(code), ["unread S.x"]);
    // A field only a test build has, and that build never reads.
    let code = "pub struct S { #[cfg(test)] x: u8, y: E }
                pub enum E { #[cfg(test)] A { z: u8 }, B }
                pub fn run() -> S { S { #[cfg(test)] x: 1, y: E::B } }
                fn get(s: S) { s.y; }";
    assert_eq!(reported(code), ["unread S.x", "unread E::A.z"]);
}
