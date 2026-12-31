use super::{indexed, verdict, verdict_on, Verdict};

const LEN: &str = "pub fn ‹+len@b›() {}";

#[test]
fn a_namesake_in_another_crate_is_no_use() {
    for (what, a, expected) in [
        (
            "its own",
            "fn ‹+len@a›() {} pub fn ‹+run@a›() { ‹len@a›() }",
            Verdict::Nobody,
        ),
        (
            "this one",
            "pub fn ‹+run@a›() { b::‹len@b›() }",
            Verdict::Production,
        ),
        (
            "std's",
            "pub fn ‹+run@a›() { \"\".‹len=str/len().@core›(); }",
            Verdict::Nobody,
        ),
        (
            "a local",
            "pub fn ‹+run@a›() { let ‹+len=› = 1; drop(‹len=›); }",
            Verdict::Nobody,
        ),
        (
            "behind an alias",
            "use b::‹len@b› as l; pub fn ‹+run@a›() { ‹l=len().@b›() }",
            Verdict::Production,
        ),
        ("imported only", "pub use b::‹len@b›;", Verdict::Nobody),
        ("in a comment", "// len() is fast", Verdict::Nobody),
    ] {
        assert_eq!(verdict("len", LEN, a), expected, "{what}");
    }
}

#[test]
fn tests_are_told_from_production() {
    for (what, path, a) in [
        (
            "a test function",
            "a/src/lib.rs",
            "#[test] fn ‹+t@a›() { b::‹len@b›() }",
        ),
        (
            "a test module",
            "a/src/lib.rs",
            "#[cfg(test)] mod t { fn ‹+h@a›() { b::‹len@b›() } }",
        ),
        (
            "a test statement",
            "a/src/lib.rs",
            "fn ‹+h@a›() { #[cfg(test)] b::‹len@b›(); }",
        ),
        (
            "a test file",
            "a/tests/it.rs",
            "fn ‹+h@a›() { b::‹len@b›() }",
        ),
        (
            "in a macro",
            "a/src/lib.rs",
            "#[test] fn ‹+t@a›() { assert!(b::‹len@b›() == 1) }",
        ),
    ] {
        let code = indexed(&[("b/src/lib.rs", LEN), (path, a), ("a/src/main.rs", "")]);
        assert_eq!(verdict_on(&code, "len"), Verdict::Tests, "{what}");
    }
}

#[test]
fn a_use_by_itself_is_none() {
    let itself = "pub fn ‹+len@b›(n: u8) { if n > 0 { ‹len@b›(n - 1) } }";
    assert_eq!(verdict("len", itself, ""), Verdict::Nobody);
    let own_block = "pub struct ‹+T=T#@b›; impl ‹T=T#@b› { fn ‹+new=impl#[T]new().@b›() -> ‹T=T#@b› { ‹T=T#@b› } }";
    assert_eq!(verdict("T", own_block, ""), Verdict::Nobody);
    let of_a_trait =
        "pub struct ‹+T=T#@b›; impl Clone for ‹T=T#@b› { fn clone(&self) -> Self { ‹T=T#@b› } }";
    assert_eq!(verdict("T", of_a_trait, ""), Verdict::Nobody);
    let by_another =
        "pub struct ‹+T=T#@b›; impl ‹T=T#@b› {} pub fn ‹+make@b›() -> ‹T=T#@b› { ‹T=T#@b› }";
    assert_eq!(verdict("T", by_another, ""), Verdict::Production);
}

#[test]
fn a_use_of_a_variant_is_one_of_the_enum() {
    let shape = "pub enum ‹+Shape=Shape#@b› { ‹+Round=Shape#Round#@b› }";
    let imported = "use b::‹Shape=Shape#@b›::*; pub fn ‹+run@a›() { drop(‹Round=Shape#Round#@b›) }";
    assert_eq!(verdict("Shape", shape, imported), Verdict::Production);
    let in_its_impl = "pub enum ‹+Shape=Shape#@b› { ‹+Round=Shape#Round#@b› }
        impl ‹Shape=Shape#@b› { fn ‹+new=impl#[Shape]new().@b›() -> Self { ‹Shape=Shape#@b›::‹Round=Shape#Round#@b› } }";
    assert_eq!(verdict("Shape", in_its_impl, ""), Verdict::Nobody);
}

#[test]
fn columns_are_counted_in_bytes() {
    let a = "pub fn ‹+run@a›() { let _ = \"größer → kleiner\"; b::‹len@b›() }";
    assert_eq!(verdict("len", LEN, a), Verdict::Production);
    let own = "fn ‹+len@a›() {} pub fn ‹+run@a›() { let _ = \"größer → kleiner\"; ‹len@a›() }";
    assert_eq!(verdict("len", LEN, own), Verdict::Nobody);
}

#[test]
fn a_raw_name_is_the_same_name() {
    let verdict_with = |a| {
        let code = indexed(&[
            ("b/src/lib.rs", "pub fn ‹+r#try=try().@b›() {}"),
            ("a/src/lib.rs", a),
        ]);
        let declaration = ("b/src/lib.rs", (1, "pub fn ".len()), "r#try");
        let resolved = super::resolved_of(
            &code.index,
            &code.parsed,
            &Default::default(),
            &[declaration],
        );
        resolved.verdict(declaration)
    };
    assert_eq!(verdict_with(""), Verdict::Nobody);
    assert_eq!(
        verdict_with("macro_rules! m { () => { b::r#try() } }"),
        Verdict::Unclear
    );
}

#[test]
fn what_syn_does_not_read_is_production() {
    let a = "unsafe extern \"C\" { pub safe fn ‹+abs@a›(n: ‹T=T#@b›) -> i32; }";
    assert_eq!(
        verdict("T", "pub struct ‹+T=T#@b›;", a),
        Verdict::Production
    );
}

#[test]
fn a_file_that_is_not_analysed_may_use_it() {
    let mut code = indexed(&[
        ("b/src/lib.rs", LEN),
        ("gen/out.rs", "fn ‹+g@g›() { b::‹len@b›() }"),
    ]);
    code.parsed.truncate(1);
    assert_eq!(verdict_on(&code, "len"), Verdict::Production);
}
