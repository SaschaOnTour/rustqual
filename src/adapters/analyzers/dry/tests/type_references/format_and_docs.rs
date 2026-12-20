use super::*;

#[test]
fn a_name_used_only_through_inline_format_args_counts() {
    // `proc_macro2` lexes a string as ONE literal, so a token walk never sees
    // `PREFIX` here. Inline format arguments have been idiomatic since Rust
    // 2021 — missing them would report constants that are plainly in use.
    let set = refs(r#"fn f() -> String { format!("{PREFIX}{path}") }"#);
    assert!(
        set.contains("PREFIX"),
        "interpolated name is a use: {set:?}"
    );
    assert!(set.contains("path"));
}

#[test]
fn names_in_a_format_spec_count_too() {
    // `{value:>width$}` names two arguments, not one.
    let set = refs(r#"fn f() { println!("{value:>width$}"); }"#);
    assert!(set.contains("value") && set.contains("width"), "{set:?}");
}

#[test]
fn a_positional_placeholder_contributes_nothing() {
    let set = refs(r#"fn f() { println!("{0} {:?}", x); }"#);
    assert!(!set.contains("0"));
}

#[test]
fn a_name_in_an_intra_doc_link_counts() {
    // `/// see [`MAX`]` is a real reference: deleting `MAX` breaks the link and
    // rustdoc warns about it. Only bracketed link targets count — harvesting
    // every word of prose would let any type whose name appears in a sentence
    // keep itself alive.
    let set = refs("/// See [`MAX`] and [Config] and [the docs](Parser).\npub fn f() {}");
    assert!(set.contains("MAX"), "code-span link target: {set:?}");
    assert!(set.contains("Config"), "plain link target: {set:?}");
    assert!(set.contains("Parser"), "link with text: {set:?}");
}

#[test]
fn prose_in_a_doc_comment_is_not_a_reference() {
    let set = refs("/// This parses a Config from the Parser.\npub fn f() {}");
    assert!(
        !set.contains("Config") && !set.contains("Parser"),
        "{set:?}"
    );
}

#[test]
fn a_name_used_only_in_a_doc_test_is_a_test_reference() {
    // A doc example is code `cargo test` compiles and runs, so the type it
    // names is in use — but it is *test* use, even though the documented item
    // is production code. Counting it as production would hide that nothing
    // else uses the type. Doc comments arrive as one `#[doc = "…"]` attribute
    // per line, so the fence has to be tracked across them.
    let code = "/// ```\n/// let x = krate::DocTested::new();\n/// ```\npub fn documented() {}";
    let (production, tests) = split_refs("src/lib.rs", code, &[]);
    assert!(
        tests.contains("DocTested"),
        "doc-test code is test use: {tests:?}"
    );
    assert!(!production.contains("DocTested"), "not production use");
}

#[test]
fn only_its_own_mark_closes_a_doc_fence() {
    for (open, inside, close) in [
        ("```text", "~~~ ^^^ no", "```"),
        ("~~~", "```", "~~~"),
        ("````", "```", "`````"),
    ] {
        let code = format!("/// {open}\n/// {inside}\n/// {close}\n///\n/// A Word.\n/// ```\n/// DocTested::new();\n/// ```\npub fn f() {{}}");
        let (_, tests) = split_refs("src/lib.rs", &code, &[]);
        assert!(
            tests.contains("DocTested") && !tests.contains("Word"),
            "{open}"
        );
    }
}

#[test]
fn prose_outside_a_doc_fence_is_still_not_a_reference() {
    // The fence is what separates code from prose; without it, any type named
    // in a sentence would keep itself alive.
    let set = refs("/// Builds a DocTested from a Parser.\npub fn documented() {}");
    assert!(
        !set.contains("DocTested") && !set.contains("Parser"),
        "{set:?}"
    );
}
