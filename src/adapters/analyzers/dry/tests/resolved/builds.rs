//! An index describes one build. Several say what happens in each.

use super::indexed::indexed_for;
use super::{indexed, verdict, verdict_on, Verdict};

const PEERS: &str = "pub struct ‹+Tls=Tls#@b›; impl ‹Tls=Tls#@b› { \
     pub fn ‹+peer=impl#[Tls]peer().@b›(&self) {} }";

#[test]
fn code_of_another_build_uses_what_it_names() {
    let calls = "pub fn ‹+run@a›() { c.‹peer=impl#[Plain]peer().@x›(); }";
    for (off, expected) in [
        (
            "#[cfg(windows)] fn f(c: Tls) { c.peer() }",
            Verdict::Unclear,
        ),
        // This use shows in the index of that build only.
        (
            "#[cfg(feature = \"x\")] use b::‹Tls=Tls#@b› as Kind;",
            Verdict::Nobody,
        ),
    ] {
        let a = format!("{off} {calls}");
        assert_eq!(verdict("peer", PEERS, &a), expected, "{off}");
    }
}

#[test]
fn an_index_for_each_build_tells_what_each_uses() {
    let a = |used: &str| {
        format!(
            "#[cfg(not(feature = \"tls\"))] use b::Plain as Conn; #[cfg(feature = \"tls\")] use b::Tls as Conn;
             pub fn ‹+run@a›(c: Conn) {{ c.‹peer=impl#[{used}›() }}"
        )
    };
    let (plain, tls) = (a("Plain]peer().@x"), a("Tls]peer().@b"));
    let one = [("b/src/lib.rs", PEERS), ("a/src/lib.rs", plain.as_str())];
    let other = [("b/src/lib.rs", PEERS), ("a/src/lib.rs", tls.as_str())];
    assert_eq!(verdict_on(&indexed(&one), "peer"), Verdict::Nobody);
    let both = indexed_for(&[&one, &other]);
    assert_eq!(verdict_on(&both, "peer"), Verdict::Production);
}

#[test]
fn a_place_one_of_the_builds_explains_is_not_open() {
    let b = "pub fn ‹+len@b›() {}";
    let linux = "#[cfg(windows)] fn run(len: u8) { drop(len) }";
    let windows = "#[cfg(windows)] fn ‹+run@a›(‹+len=›: u8) { drop(‹len=›) }";
    let one = [("b/src/lib.rs", b), ("a/src/lib.rs", linux)];
    let other = [("b/src/lib.rs", b), ("a/src/lib.rs", windows)];
    assert_eq!(verdict_on(&indexed(&one), "len"), Verdict::Unclear);
    assert_eq!(
        verdict_on(&indexed_for(&[&one, &other]), "len"),
        Verdict::Nobody
    );
}

#[test]
fn a_function_each_build_has_its_own_of_is_judged() {
    let one = [(
        "b/src/lib.rs",
        "#[cfg(unix)]\npub fn ‹+len@b›() {}\n#[cfg(windows)]\npub fn len() {}",
    )];
    let other = [(
        "b/src/lib.rs",
        "#[cfg(unix)]\npub fn len() {}\n#[cfg(windows)]\npub fn ‹+len@b›() {}",
    )];
    let both = indexed_for(&[&one, &other]);
    assert_eq!(verdict_on(&both, "len"), Verdict::Nobody);
}
