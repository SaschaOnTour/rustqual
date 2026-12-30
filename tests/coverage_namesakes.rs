//! A coverage report speaks of each function by its symbol; namesakes — a
//! method and a free function of one name — are told apart by line and
//! owner, and what cannot be told apart is no measurement.

use std::process::Command;

/// The tq findings of a run over `lib` with `report`, as (kind, function).
fn tq_findings(lib: &str, report: &str) -> Vec<(String, String)> {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "[duplicates]\nenabled = false\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("lcov.info"), report).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([
            ".",
            "--no-fail",
            "--format",
            "json",
            "--coverage",
            "lcov.info",
        ])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let warnings = json["tq_warnings"].as_array().cloned().unwrap_or_default();
    let mut found: Vec<(String, String)> = warnings
        .iter()
        .map(|w| {
            let field = |k: &str| w[k].as_str().unwrap().to_string();
            (field("kind"), field("function_name"))
        })
        .collect();
    found.sort();
    found
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = list
        .iter()
        .map(|(k, f)| (k.to_string(), f.to_string()))
        .collect();
    out.sort();
    out
}

/// The method's branch and the free function share line 2; the free one
/// ran, the method did not. Real v0 symbols.
const SAME_LINE: &str = "pub struct B(pub u8);\n\
impl B { pub fn q(&self) -> u8 { if self.0>1 {1}else{0} } } pub fn q() -> u8 { 1 }\n\
// qual:api\npub fn run() -> u8 { B(1).q() + q() }\n\
#[cfg(test)] mod tests {\n\n#[test]fn check(){assert_eq!(super::q(),1);}\n}\n";

const SAME_LINE_REPORT: &str = "SF:src/lib.rs\n\
FN:4,_RNvCs4q5wbpfGIrs_14probe_cov_same3run\n\
FN:2,_RNvMCs4q5wbpfGIrs_14probe_cov_sameNtB2_1B1q\n\
FN:7,_RNvNtCs4q5wbpfGIrs_14probe_cov_same5testss_5check\n\
FN:2,_RNvCs4q5wbpfGIrs_14probe_cov_same1q\n\
FNDA:0,_RNvCs4q5wbpfGIrs_14probe_cov_same3run\n\
FNDA:0,_RNvMCs4q5wbpfGIrs_14probe_cov_sameNtB2_1B1q\n\
FNDA:1,_RNvNtCs4q5wbpfGIrs_14probe_cov_same5testss_5check\n\
FNDA:1,_RNvCs4q5wbpfGIrs_14probe_cov_same1q\n\
DA:2,1\nDA:4,0\nDA:7,1\nend_of_record\n";

/// The method never ran: it is uncovered, its logic untested whatever the
/// shared line says, and the test of the free function tests not it.
#[test]
fn a_method_beside_a_free_namesake_is_measured_on_its_own() {
    let found = tq_findings(SAME_LINE, SAME_LINE_REPORT);
    let expected = pairs(&[
        ("uncovered", "B::q"),
        ("untested", "B::q"),
        ("untested_logic", "B::q"),
        ("uncovered", "run"),
        ("untested_logic", "run"),
    ]);
    assert_eq!(found, expected);
}

/// A generic function is one symbol per instantiation, its name followed by
/// the type arguments.
#[test]
fn a_generic_function_is_measured() {
    let lib = "pub struct Input;\npub fn foo<T>(_:T){}\n// qual:api\npub fn run(){foo(Input)}\n\
               // qual:api\npub fn other()->u8{1}\n\
               #[cfg(test)] mod tests {\n\n#[test]fn check(){assert_eq!(super::other(),1);}\n}\n";
    let report = "SF:src/lib.rs\nFN:2,_RINvCs3g0yFHUHh70_13probe_cov_gen3foopEB2_\n\
                  FN:6,_RNvCs3g0yFHUHh70_13probe_cov_gen5other\n\
                  FNDA:0,_RINvCs3g0yFHUHh70_13probe_cov_gen3foopEB2_\n\
                  FNDA:1,_RNvCs3g0yFHUHh70_13probe_cov_gen5other\nDA:2,0\nDA:6,1\nend_of_record\n";
    let found = tq_findings(lib, report);
    assert!(
        found.contains(&("uncovered".into(), "foo".into())),
        "{found:?}"
    );
}

/// A report naming only the free `q`, on its own line, says nothing about
/// the method: no invented zero for it, and its finding stays inferred.
#[test]
fn a_record_of_another_line_says_nothing_about_a_function() {
    let lib = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n\
               pub fn q() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { B(1).q() + q() }\n\
               #[cfg(test)] mod tests {\n\n#[test]fn check(){assert_eq!(super::q(),1);}\n}\n";
    let report = "SF:src/lib.rs\nFN:3,q\nFNDA:0,q\nend_of_record\n";
    let found = tq_findings(lib, report);
    let expected = pairs(&[("uncovered", "q"), ("untested", "B::q")]);
    assert_eq!(found, expected);
}

/// Functions only a run vouches for, no test calling them: the report's
/// runs decide, matched at the line the record names (a `pub(crate)` on
/// the line above the name included). Run, they are tested; never run,
/// they are untested.
#[test]
fn a_run_alone_says_whether_a_function_is_tested() {
    let lib = "pub fn helper() -> u8 { 1 }\npub mod m {\n    pub struct B;\n    impl B {\n        pub(crate)\n        \
               fn work(&self) -> u8 { 2 }\n    }\n}\n// qual:api\npub fn run() -> u8 { helper() + m::B.work() }\n\
               #[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { assert!(true); }\n}\n";
    let report = |helper: u32, work: u32| {
        format!(
            "SF:src/lib.rs\nFN:1,_ZN6sample6helper17h0123456789abcdefE\n\
             FN:5,_ZN6sample1m1B4work17h0123456789abcdefE\n\
             FNDA:{helper},_ZN6sample6helper17h0123456789abcdefE\n\
             FNDA:{work},_ZN6sample1m1B4work17h0123456789abcdefE\n\
             DA:1,{helper}\nDA:6,{work}\nend_of_record\n"
        )
    };
    let untested = |found: Vec<(String, String)>| -> Vec<String> {
        let names = found.into_iter().filter(|(kind, _)| kind == "untested");
        names.map(|(_, name)| name).collect()
    };
    assert_eq!(
        untested(tq_findings(lib, &report(3, 2))),
        Vec::<String>::new()
    );
    assert_eq!(
        untested(tq_findings(lib, &report(0, 0))),
        ["helper", "m::B::work"]
    );
}

/// `impl T<u8> for B` and `impl T<u16> for B` on one line: only the second
/// never ran, and the trait's arguments say which run is whose (#89 R6-11).
#[test]
fn a_trait_argument_tells_two_impls_on_one_line_apart() {
    let lib = "pub trait T<A>{fn q()->u8;}\n\
               pub struct B; impl T<u8> for B{fn q()->u8{1}} impl T<u16> for B{fn q()->u8{2}}\n\
               // qual:api\npub fn run()->u8{<B as T<u8>>::q()+<B as T<u16>>::q()}\n\
               #[test]fn check(){assert_eq!(<B as T<u8>>::q(),1);}\n";
    let report = "SF:src/lib.rs\n\
                  FN:2,_RNvXCs5kkBy80SqlW_14probe_traitgenNtB2_1BINtB2_1ThE1q\n\
                  FN:2,_RNvXs_Cs5kkBy80SqlW_14probe_traitgenNtB4_1BINtB4_1TtE1q\n\
                  FNDA:1,_RNvXCs5kkBy80SqlW_14probe_traitgenNtB2_1BINtB2_1ThE1q\n\
                  FNDA:0,_RNvXs_Cs5kkBy80SqlW_14probe_traitgenNtB4_1BINtB4_1TtE1q\n\
                  DA:2,1\nend_of_record\n";
    assert_eq!(tq_findings(lib, report), pairs(&[("uncovered", "B::q")]));
}
