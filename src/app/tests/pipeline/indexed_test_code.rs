//! Test code with a SCIP index: a use in a document the analysis does not
//! read starts the search for what tests reach; one it reads is an edge,
//! reached or not.

use std::sync::Arc;

use crate::adapters::analyzers::dry::tests::resolved::indexed::indexed;
use crate::app::pipeline::run_analysis;
use crate::config::Config;

/// The test-quality findings of `result`, as kind and function.
fn tq_of(result: &crate::report::AnalysisResult) -> Vec<String> {
    let tq = result.findings.test_quality.iter();
    tq.map(|f| format!("{:?} {}", f.kind, f.function_name))
        .collect()
}

#[test]
fn a_test_helper_only_the_index_sees_in_use_is_neither_dead_nor_leaves_untested() {
    // `include!` of a file the index lists calls `helper`: that use is in no
    // analysed file, so the search starts there and `compute` is tested,
    // though `other`, which nothing calls, calls `helper` too. `cases.rs` stands for the included file: indexed,
    // not analysed.
    let code = indexed(&[
        (
            "b/src/lib.rs",
            "// qual:api\npub fn ‹+work=work().@b›() { ‹compute=compute().@b›() }\npub fn ‹+compute=compute().@b›() {}\n#[cfg(test)] mod helpers;\n#[cfg(test)] mod tests;",
        ),
        (
            "b/src/helpers.rs",
            "pub fn ‹+helper=helpers/helper().@b›() { crate::‹compute=compute().@b›() }\npub fn ‹+other=helpers/other().@b›(n: u8) { if n > 0 { ‹helper=helpers/helper().@b›() } }",
        ),
        (
            "b/src/tests.rs",
            "#[test] fn ‹+ok=tests/ok().@b›() { include!(\"cases.inc\"); assert!(true); }",
        ),
        (
            "b/src/cases.rs",
            "fn ‹+x=x().@b›() { crate::helpers::‹helper=helpers/helper().@b›() }",
        ),
    ]);
    let mut parsed = code.parsed;
    parsed.retain(|(path, _, _)| path != "b/src/cases.rs");
    let mut config = Config::default();
    config.index = Some(Arc::new(code.index));
    let result = run_analysis(parsed, &config);
    let dry = result.findings.dry.iter();
    let dry: Vec<_> = dry.map(|f| format!("{:?}", f.kind)).collect();
    let tq = tq_of(&result);
    assert_eq!(dry, ["DeadCodeUncalled"], "only `other`: {dry:?}");
    assert_eq!(tq, ["NoSut ok"]);
}

#[test]
fn a_helper_no_test_reaches_tests_nothing_with_the_index_too() {
    // The index sees `outer` call `leaf`; no test reaches either.
    let code = indexed(&[(
        "b/src/lib.rs",
        "pub fn ‹+compute=compute().@b›() -> u8 { 1 }\n// qual:api\npub fn ‹+work=work().@b›() -> u8 { ‹compute=compute().@b›() }\n#[cfg(test)]\nmod t {\n    fn ‹+outer=t/outer().@b›() -> u8 { ‹leaf=t/leaf().@b›() }\n    fn ‹+leaf=t/leaf().@b›() -> u8 { crate::‹compute=compute().@b›() }\n}",
    )]);
    let mut config = Config::default();
    config.index = Some(Arc::new(code.index));
    let result = run_analysis(code.parsed, &config);
    let tq = tq_of(&result);
    assert_eq!(tq, ["Untested compute"]);
}

#[test]
fn an_import_in_a_file_the_analysis_does_not_read_starts_the_search_known_limit() {
    // The index does not say that a use in an unread file is only an import
    // (`use crate::helpers::helper;` in an `include!`d `.inc`): it starts the
    // search like a call, and what `helper` calls counts as tested (a missed
    // finding).
    let code = indexed(&[
        (
            "b/src/lib.rs",
            "// qual:api\npub fn ‹+work=work().@b›() { ‹compute=compute().@b›() }\npub fn ‹+compute=compute().@b›() {}\n#[cfg(test)] mod helpers;",
        ),
        (
            "b/src/helpers.rs",
            "pub fn ‹+helper=helpers/helper().@b›() { crate::‹compute=compute().@b›() }",
        ),
        (
            "b/src/cases.rs",
            "use crate::helpers::‹helper=helpers/helper().@b›;",
        ),
    ]);
    let mut parsed = code.parsed;
    parsed.retain(|(path, _, _)| path != "b/src/cases.rs");
    let mut config = Config::default();
    config.index = Some(Arc::new(code.index));
    let result = run_analysis(parsed, &config);
    let tq = tq_of(&result);
    assert_eq!(tq, Vec::<String>::new());
}
