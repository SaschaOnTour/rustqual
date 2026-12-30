//! A coverage report speaks of each function by its symbol and where it
//! starts; namesakes — a method and a free function of one name — are told
//! apart by that place alone: an `llvm-cov` JSON export gives the column,
//! lcov the line only, and what cannot be told apart is no measurement.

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

/// An `llvm-cov` JSON export of `src/lib.rs`: each function as
/// `(symbol, line, 1-based column, hits)` where its header starts, each
/// line as `(line, hits)`, no other line mapped.
fn json_report(functions: &[(&str, usize, usize, u64)], lines: &[(usize, u64)]) -> String {
    let function = |(name, line, column, count): &(&str, usize, usize, u64)| {
        format!(
            r#"{{"name":"{name}","count":{count},"filenames":["src/lib.rs"],"regions":[[{line},{column},{line},{},{count},0,0,0]]}}"#,
            column + 1
        )
    };
    let segment = |(line, count): &(usize, u64)| {
        format!("[{line},1,{count},true,true,false],[{line},999,0,false,false,false]")
    };
    let functions: Vec<String> = functions.iter().map(function).collect();
    let segments: Vec<String> = lines.iter().map(segment).collect();
    format!(
        r#"{{"data":[{{"files":[{{"filename":"src/lib.rs","segments":[{}]}}],"functions":[{}]}}]}}"#,
        segments.join(","),
        functions.join(",")
    )
}

/// The 1-based column where the `nth` (0-based) `needle` starts on `line`
/// (1-based) of `lib`.
fn column_of(lib: &str, line: usize, needle: &str, nth: usize) -> usize {
    let text = lib.lines().nth(line - 1).unwrap();
    let at = text.match_indices(needle).nth(nth).unwrap().0;
    at + 1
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

/// The method never ran. lcov places both on line 2 and so says nothing
/// about either: the method's finding comes from the call graph. A JSON export places
/// each by its column: the method is uncovered, its logic untested whatever
/// the shared line says, and the test of the free function tests not it.
#[test]
fn a_method_beside_a_free_namesake_is_measured_on_its_own() {
    let found = tq_findings(SAME_LINE, SAME_LINE_REPORT);
    let expected = pairs(&[
        ("uncovered", "run"),
        ("untested", "B::q"),
        ("untested_logic", "run"),
    ]);
    assert_eq!(found, expected, "lcov");
    let method = column_of(SAME_LINE, 2, "pub fn q", 0);
    let free = column_of(SAME_LINE, 2, "pub fn q", 1);
    let report = json_report(
        &[
            ("_RNvCs4q5wbpfGIrs_14probe_cov_same3run", 4, 1, 0),
            ("_RNvMCs4q5wbpfGIrs_14probe_cov_sameNtB2_1B1q", 2, method, 0),
            (
                "_RNvNtCs4q5wbpfGIrs_14probe_cov_same5testss_5check",
                7,
                1,
                1,
            ),
            ("_RNvCs4q5wbpfGIrs_14probe_cov_same1q", 2, free, 1),
        ],
        &[(2, 1), (4, 0), (7, 1)],
    );
    let expected = pairs(&[
        ("uncovered", "B::q"),
        ("untested", "B::q"),
        ("untested_logic", "B::q"),
        ("uncovered", "run"),
        ("untested_logic", "run"),
    ]);
    assert_eq!(tq_findings(SAME_LINE, &report), expected, "json");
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
/// never ran. lcov cannot say which run is whose, what the symbols spell
/// notwithstanding (#89 R6-11, R7-02); a JSON export can.
#[test]
fn the_column_tells_two_impls_on_one_line_apart() {
    let lib = "pub trait T<A>{fn q()->u8;}\n\
               pub struct B; impl T<u8> for B{fn q()->u8{1}} impl T<u16> for B{fn q()->u8{2}}\n\
               // qual:api\npub fn run()->u8{<B as T<u8>>::q()+<B as T<u16>>::q()}\n\
               #[test]fn check(){assert_eq!(<B as T<u8>>::q(),1);}\n";
    let (u8_impl, u16_impl) = (
        "_RNvXCs5kkBy80SqlW_14probe_traitgenNtB2_1BINtB2_1ThE1q",
        "_RNvXs_Cs5kkBy80SqlW_14probe_traitgenNtB4_1BINtB4_1TtE1q",
    );
    let lcov = format!(
        "SF:src/lib.rs\nFN:2,{u8_impl}\nFN:2,{u16_impl}\nFNDA:1,{u8_impl}\nFNDA:0,{u16_impl}\n\
         DA:2,1\nend_of_record\n"
    );
    assert_eq!(tq_findings(lib, &lcov), pairs(&[]), "lcov");
    let json = json_report(
        &[
            (u8_impl, 2, column_of(lib, 2, "fn q", 0), 1),
            (u16_impl, 2, column_of(lib, 2, "fn q", 1), 0),
        ],
        &[(2, 1)],
    );
    assert_eq!(
        tq_findings(lib, &json),
        pairs(&[("uncovered", "B::q")]),
        "json"
    );
}

/// `llvm-cov` counts columns in bytes, the analysis in characters (`Größe`
/// is five characters, seven bytes), and rustc and `syn` both leave a
/// byte-order mark out of line 1: each run still finds its function.
/// Columns as a real export gives them.
#[test]
fn a_column_in_bytes_finds_its_function() {
    let wide = "pub struct Größe; impl Größe { pub fn q() -> u8 { 1 } } /* äöü */ pub fn q() -> u8 { 2 }\n\
                #[test] fn t() { assert_eq!(q(), 2); }\n\
                // qual:api\npub fn run() -> u8 { Größe::q() + q() }\n";
    // Byte columns without the mark: `pub fn q` of `B` at 24, the free one at 49.
    let marked = "\u{feff}pub struct B; impl B { pub fn q() -> u8 { 1 } } pub fn q() -> u8 { 2 }\n\
                  #[test] fn t() { assert_eq!(q(), 2); }\n\
                  // qual:api\npub fn run() -> u8 { B::q() + q() }\n";
    let cases = [
        (
            wide,
            74,
            ("_RNvMCs8q1dM3Ojmv2_9colprobe2NtB2_u9Gre_6ka8i1q", 36),
            "Größe::q",
        ),
        (
            marked,
            49,
            ("_RNvMCs8q1dM3Ojmv2_9colprobe2NtB2_1B1q", 24),
            "B::q",
        ),
    ];
    for (lib, free, (method, column), unrun) in cases {
        let json = json_report(
            &[
                ("_RNvCs8q1dM3Ojmv2_9colprobe21q", 1, free, 1),
                (method, 1, column, 0),
            ],
            &[(1, 1)],
        );
        let expected = pairs(&[("uncovered", unrun), ("untested", unrun)]);
        assert_eq!(tq_findings(lib, &json), expected, "{unrun}");
    }
}
