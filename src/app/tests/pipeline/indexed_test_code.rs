//! Test code with a SCIP index: what the index sees in use starts the
//! search for what tests reach.

use std::sync::Arc;

use crate::adapters::analyzers::dry::tests::resolved::indexed::indexed;
use crate::app::pipeline::run_analysis;
use crate::config::Config;

#[test]
fn a_test_helper_the_index_sees_in_use_is_neither_dead_nor_leaves_untested() {
    // `include!` of a file the index lists calls `helper`: the names see no
    // caller, the index does, so `helper` is no ring and what it calls is
    // tested. `cases.rs` stands for the included file: indexed, not analysed.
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
    let tq = result.findings.test_quality.iter();
    let tq: Vec<_> = tq
        .map(|f| format!("{:?} {}", f.kind, f.function_name))
        .collect();
    assert_eq!(dry, ["DeadCodeUncalled"], "only `other`: {dry:?}");
    // What the test reaches through `include!` it reaches unseen by names
    // (TQ-002 reads no index): a documented limit.
    assert_eq!(tq, ["NoSut ok"]);
}
