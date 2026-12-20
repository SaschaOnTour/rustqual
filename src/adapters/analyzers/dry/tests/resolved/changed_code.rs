//! The index is older than the code.

use super::{indexed, resolved_of, verdict_on, Indexed, Verdict};

/// `b::len`, and what is now in `a/src/lib.rs`, indexed as `then`.
fn changed(then: &str, now: &str) -> Indexed {
    let mut code = indexed(&[
        ("b/src/lib.rs", "pub fn ‹+len@b›() {}"),
        ("a/src/lib.rs", then),
    ]);
    code.parsed[1].1 = now.to_string();
    code.parsed[1].2 = syn::parse_file(now).expect("parse");
    code
}

#[test]
fn an_index_that_does_not_fit_one_file_says_nothing_at_all() {
    let then = "fn ‹+run@a›() {}";
    for now in [
        "pub fn run() {}",
        "\n\nfn f() {}",
        "fn runs() {}",
        "fn xrun() {}",
        "",
    ] {
        let code = changed(then, now);
        let resolved = resolved_of(&code.index, &code.parsed, &Default::default(), &[]);
        assert_eq!(resolved.outdated, ["a/src/lib.rs"], "{now}");
        assert_eq!(verdict_on(&code, "len"), Verdict::Unclear, "{now}");
    }
    assert_eq!(
        verdict_on(&changed(then, "fn run() {}"), "len"),
        Verdict::Nobody
    );
}

#[test]
fn an_index_older_than_a_file_says_nothing_at_all() {
    // Every place still fits, but `a::len` has become `b::len`.
    let mut code = changed(
        "fn ‹+run@a›() { a::‹len@a›() } fn ‹+len@a›() {}",
        "fn run() { b::len() } fn len() {}",
    );
    assert_eq!(verdict_on(&code, "len"), Verdict::Nobody);
    code.index.outdated = vec!["a/src/lib.rs".to_string()];
    assert_eq!(verdict_on(&code, "len"), Verdict::Unclear);
}

#[test]
fn an_index_of_other_code_says_nothing_at_all() {
    let mut code = changed("", "");
    assert_eq!(verdict_on(&code, "len"), Verdict::Nobody);
    code.index.foreign = vec!["other.scip".to_string()];
    assert_eq!(verdict_on(&code, "len"), Verdict::Unclear);
    let resolved = resolved_of(&code.index, &code.parsed, &Default::default(), &[]);
    assert_eq!(resolved.foreign, ["other.scip"]);
}

#[test]
fn a_call_added_since_leaves_it_open() {
    let now = "fn run() {}\nfn new() { b::len() }";
    assert_eq!(
        verdict_on(&changed("fn ‹+run@a›() {}", now), "len"),
        Verdict::Unclear
    );
}

#[test]
fn another_name_in_the_place_of_the_old_one_is_not_explained() {
    let code = changed(
        "fn ‹+run@a›() { ‹abc@a›() } fn ‹+abc@a›() {}",
        "fn run() { len() } fn abc() {}",
    );
    assert_eq!(verdict_on(&code, "len"), Verdict::Unclear);
}

#[test]
fn the_place_of_an_operator_is_no_misfit() {
    for code in [
        "pub fn ‹+run@a›(v: &[u8]) { if v.len()‹ =eq().@core›== 2 { v‹[=index().@core›0]; } }",
        "pub fn ‹+run@a›(v: u8) -> u8 {\n    v‹// a half=lib/div().@core›\n        / 2\n}",
    ] {
        let code = indexed(&[("a/src/lib.rs", code)]);
        let resolved = resolved_of(&code.index, &code.parsed, &Default::default(), &[]);
        assert_eq!((resolved.outdated.len(), resolved.fitting), (0, 1));
    }
}
