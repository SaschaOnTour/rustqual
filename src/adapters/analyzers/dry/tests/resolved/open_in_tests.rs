//! An open place in test code can be no use by production.

use super::{indexed, verdict_on, Verdict};

const LEN: &str = "pub fn ‹+len@b›() {}";

#[test]
fn what_only_a_test_may_mean_is_not_left_open() {
    for (what, path, a) in [
        (
            "a macro in a test",
            "a/src/lib.rs",
            "#[test] fn ‹+t@a›() { ext!(len; ()) }",
        ),
        (
            "a macro of a test module",
            "a/src/lib.rs",
            "#[cfg(test)] mod t { macro_rules! m { () => { len() } } }",
        ),
        (
            "a text in a test",
            "a/src/lib.rs",
            "#[test] fn ‹+t@a›() { ext(\"{len}\") }",
        ),
        (
            "a text in a test file",
            "a/tests/it.rs",
            "fn ‹+h@a›() { ext(\"{len}\") }",
        ),
        (
            "an example",
            "a/src/lib.rs",
            "/// ```\n/// len();\n/// ```\npub fn ‹+run@a›() {}",
        ),
    ] {
        let b = LEN.replace("fn", "const").replace("() {}", ": u8 = 1;");
        let b = if a.contains("{len}") {
            b.replace("@b", "=len.@b")
        } else {
            LEN.to_string()
        };
        let code = indexed(&[("b/src/lib.rs", &b), (path, a), ("a/src/main.rs", "")]);
        assert_eq!(verdict_on(&code, "len"), Verdict::Tests, "{what}");
        // The same beside a place in production.
        let a = format!("{a}\npub fn ‹+other@a›() {{ ext!(len; ()) }}");
        let code = indexed(&[("b/src/lib.rs", &b), ("a/src/lib.rs", &a)]);
        assert_eq!(verdict_on(&code, "len"), Verdict::Unclear, "{what}");
    }
}
