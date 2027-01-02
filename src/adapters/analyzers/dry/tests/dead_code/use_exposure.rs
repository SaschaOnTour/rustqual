use super::*;

/// A re-export in each of its spellings, with the function it names never
/// called anywhere.
const REEXPORT_ONLY: &[(&str, &str)] = &[
    (
        "plain",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work;\nfn main() {}",
    ),
    (
        "renamed",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work as perform_work;\nfn main() {}",
    ),
    (
        "grouped",
        "mod foo { pub fn do_work() { let x = 1; } pub fn other() {} }\npub use foo::{do_work, other};\nfn main() {}",
    ),
];

#[test]
fn a_re_export_is_exposure_not_consumption() {
    // `pub use` says where an item can be *named from*; it says nothing about
    // whether anything names it. Counting it as usage hid dead items behind
    // their own facade — in one workspace audit, 56 of them. A re-exported
    // entry point that the workspace really does not consume is `qual:api`
    // territory, and a spent `qual:api` is already a finding.
    for (label, code) in REEXPORT_ONLY {
        let found = dead_code_warnings(&parse(code));
        let names: Vec<&str> = found.iter().map(|w| w.function_name()).collect();
        assert!(
            names.contains(&"do_work"),
            "{label}: re-exported but never called is dead: {found:?}"
        );
        assert!(
            *label != "grouped" || names.contains(&"other"),
            "{label}: every name in the group: {found:?}"
        );
    }
}

/// Each way a `use` can expose a function, followed by consumption *through*
/// what it exposed. The claim "a use is exposure, not consumption" rests on the
/// other half — that consumption through the exposed name still counts — and
/// that half is the one a bare-name call set can get wrong: under a rename the
/// call site says the alias, and the declaration's own name is never spoken.
const CONSUMED_THROUGH_EXPOSURE: &[(&str, &str)] = &[
    (
        "plain re-export",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work;\nfn main() { do_work(); }",
    ),
    (
        "renamed re-export",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work as w;\nfn main() { w(); }",
    ),
    // A test calling it too: the production call through the alias is a
    // possible one, which still keeps it out of "test only".
    (
        "renamed import called by production and a test",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as w;\nfn main() { w(); }\n#[test] fn t() { foo::do_work(); }",
    ),
    (
        "renamed private import",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as w;\nfn main() { w(); }",
    ),
    (
        "glob re-export",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::*;\nfn main() { do_work(); }",
    ),
    (
        "import inside a body",
        "mod foo { pub fn do_work() { let x = 1; } }\nfn main() { use foo::do_work; do_work(); }",
    ),
    (
        "alias of an alias",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as a;\nuse a as b;\nfn main() { b(); }",
    ),
    (
        "renamed import inside a body",
        "mod foo { pub fn do_work() { let x = 1; } }\nfn main() { use foo::do_work as w; w(); }",
    ),
    // A binding made by a `use` in module `m` is reached as `m::name` from
    // anywhere, through the path's *last* segment — the ordinary facade shape.
    (
        "renamed re-export called through its facade module",
        "mod foo { pub fn do_work() { let x = 1; } }\nmod facade { pub use crate::foo::do_work as w; }\nfn main() { facade::w(); }",
    ),
    (
        "renamed import called from a child module",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as w;\nmod child { pub fn go() { super::w(); } }\nfn main() { child::go(); }",
    ),
    (
        "renamed re-export called through the crate root",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work as w;\nmod m { pub fn go() { crate::w(); } }\nfn main() { m::go(); }",
    ),
    (
        "renamed import called from a grandchild module",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as w;\nmod a { pub mod b { pub fn go() { super::super::w(); } } }\nfn main() { a::b::go(); }",
    ),
    (
        "renamed re-export called through an alias of the crate root",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse crate as API;\npub(crate) use foo::do_work as w;\nfn main() { API::w(); }",
    ),
    (
        "renamed re-export called through an alias of an external crate",
        "mod foo { pub fn do_work() { let x = 1; } }\nextern crate dep as API;\npub(crate) use foo::do_work as w;\nfn main() { API::w(); }",
    ),
    (
        "renamed re-export called through an alias of a CamelCase external crate",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse Dep as API;\npub(crate) use foo::do_work as w;\nfn main() { API::w(); }",
    ),
    (
        "renamed re-export generated by a macro_rules! transcriber",
        "mod foo { pub fn do_work() { let x = 1; } }\n\
        macro_rules! expose { () => { mod api { pub use crate::foo::do_work as w; } }; }\nexpose!();\n\
        fn main() { api::w(); }",
    ),
    (
        "renamed import called through self::",
        "mod foo { pub fn do_work() { let x = 1; } }\nuse foo::do_work as w;\nfn main() { self::w(); }",
    ),
    (
        "renamed re-export as a struct field value",
        "mod foo { pub fn do_work() { let x = 1; } }\npub use foo::do_work as w;\nstruct Cfg { f: fn() }\nfn main() { let _ = Cfg { f: crate::w }; }",
    ),
];

#[test]
fn a_function_consumed_through_what_exposes_it_is_alive() {
    for (label, code) in CONSUMED_THROUGH_EXPOSURE {
        let found = dead_code_warnings(&parse(code));
        assert!(
            !found.iter().any(|w| w.function_name() == "do_work"),
            "{label}: {found:?}"
        );
    }
}

#[test]
fn two_renames_to_one_alias_keep_both_originals() {
    // `use x as run` in one module and `use y as run` in another is ordinary
    // Rust. A map keyed by the alias kept whichever came last and reported the
    // other original dead — and which one lost depended on walk order.
    let code = "mod w { pub fn work() { let x = 1; } pub fn other_work() { let x = 1; } }\n\
        mod one { use crate::w::work as run; pub fn a() { run(); } }\n\
        mod two { use crate::w::other_work as run; pub fn b() { run(); } }\n\
        fn main() { one::a(); two::b(); }";
    let found = dead_code_warnings(&parse(code));
    let names: Vec<&str> = found.iter().map(|w| w.function_name()).collect();
    assert!(
        !names.contains(&"work") && !names.contains(&"other_work"),
        "{found:?}"
    );
}

#[test]
fn a_rename_in_one_file_serves_a_call_site_in_another() {
    let parsed = parse2(
        "src/lib.rs",
        "mod inner;\npub use inner::work as perform;\nfn main() { inner::go(); }",
        "src/inner.rs",
        "pub fn work() { let x = 1; }\nuse crate::perform;\npub fn go() { perform(); }",
    );
    let found = dead_code_warnings(&parsed);
    assert!(
        !found.iter().any(|w| w.function_name() == "work"),
        "{found:?}"
    );
}

/// The verdict that `qual:test_helper` excuses is `testonly`, never
/// `uncalled` — and never nothing at all. Each shape here has to land on
/// exactly that verdict for `helper`, or the marker silently stops working for
/// the code it was written for.
const TEST_ONLY_THROUGH_AN_ALIAS: &[(&str, &str)] = &[
    // A test module imports the helper under another name and calls it by
    // that name: `uncalled` would be the false positive.
    (
        "test alias, called only from the test",
        "pub fn helper() { let x = 1; }\n#[cfg(test)]\nmod tests { pub use super::helper as h; fn t() { h(); } }",
    ),
    // The alias `h` exists only inside the test module, but production calls
    // its own `h`. A context-blind alias map turned that production call into
    // a production call of `helper` — no finding, so the marker read as spent.
    (
        "test alias colliding with a production name",
        "pub fn helper() { let x = 1; }\npub fn h() { let x = 1; }\nfn main() { h(); }\n\
        #[cfg(test)]\nmod tests { use super::helper as h; fn t() { h(); } }",
    ),
    // The alias sits one module up from the caller, which reaches it as
    // `super::h()`: the last segment is the head.
    (
        "test alias reached through super::",
        "pub fn helper() { let x = 1; }\n\
        #[cfg(test)]\nmod tests { use super::helper as h; mod deeper { fn t() { super::h(); } } }",
    ),
];

#[test]
fn a_helper_reached_only_through_a_test_alias_is_test_only() {
    for (label, code) in TEST_ONLY_THROUGH_AN_ALIAS {
        let found = dead_code_warnings(&parse(code));
        let verdict = found
            .iter()
            .find(|w| w.function_name() == "helper")
            .map(|w| w.kind.clone());
        assert_eq!(verdict, Some(DeadCodeKind::TestOnly), "{label}: {found:?}");
    }
}

#[test]
fn test_private_use_does_not_count_as_reexport() {
    let code = r#"
        mod foo { pub fn helper() { let x = 1; } }
        use foo::helper;
        fn main() {}
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        warnings.iter().any(|w| w.function_name() == "helper"),
        "private use import (no call) should still be flagged as uncalled"
    );
}
