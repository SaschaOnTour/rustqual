//! A finding names the function it is about, also where two functions share
//! a line, and whatever order `--sort-by-effort` puts them in. The formats
//! used to look the name up by file and line and took the first match.

use super::identity::on_line;
use super::run;

/// `z` has too many parameters and `b` mixes logic and calls, on one line
/// (`z` sorts after `b`, so the first function at the line is not it);
/// `c` calls `g` and `d` calls `h`, on another. On the last, methods, whose
/// qualified names are not their names: `S::m` mixes logic and calls, `S::k`
/// holds a magic number, `S::n` calls `S::k` through `self`.
const LIB: &str = "pub fn z(x: u8, y: u8) {} pub fn b(x: u8) { if x > 1 { g(x); } }\n\
fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\n\
fn h(x: u8) -> u8 { if x > 2 { g(x - 1) } else { x } }\n\
pub fn c(x: u8) { if x > 1 { g(x); } } pub fn d(x: u8) { if x > 2 { h(x); } }\n\
pub struct S(u8);\n\
impl S { pub fn m(&self, x: u8) { if x > self.0 { g(x); } } \
pub fn k(&self, x: u8) -> u8 { x * 42 + self.0 } pub fn n(&self) -> u8 { self.k(1) } }\n";

fn project() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), LIB).unwrap();
    let config = "[srp]\nmax_parameters = 1\n[duplicates]\nenabled = false\n\
                  [test_quality]\nenabled = false\n";
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    dir
}

#[test]
fn a_finding_names_its_own_function() {
    let dir = project();
    for sort in [&[][..], &["--sort-by-effort"][..]] {
        let listed = run(dir.path(), &[&["--findings"][..], sort].concat());
        let owner = |category: &str, line: &str| {
            listed
                .lines()
                .filter(|l| l.contains(category) && on_line(l, line.parse().unwrap()))
                .map(|l| l.rsplit(" in ").next().unwrap_or("").trim().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(owner("SRP_PARAMS", "1"), ["z"], "{sort:?}:\n{listed}");
        assert_eq!(owner("VIOLATION", "6"), ["S::m"], "{sort:?}:\n{listed}");
        assert_eq!(owner("MAGIC_NUMBER", "6"), ["S::k"], "{sort:?}:\n{listed}");
        assert_eq!(owner("VIOLATION", "1"), ["b"], "{sort:?}:\n{listed}");
        let mut both = owner("VIOLATION", "4");
        both.sort();
        assert_eq!(both, ["c", "d"], "{sort:?}:\n{listed}");
        let ai = run(dir.path(), &[&["--format", "ai-json"][..], sort].concat());
        let ai: serde_json::Value = serde_json::from_str(&ai).unwrap();
        let entries = ai["findings_by_file"]["src/lib.rs"].as_array().unwrap();
        let fns = |category: &str, line: u64| {
            let mut fns: Vec<&str> = entries
                .iter()
                .filter(|e| e["category"] == category && e["line"] == line)
                .map(|e| e["fn"].as_str().unwrap_or(""))
                .collect();
            fns.sort();
            fns
        };
        assert_eq!(fns("srp_params", 1), ["z"], "{sort:?}: {ai}");
        assert_eq!(fns("violation", 6), ["S::m"], "{sort:?}: {ai}");
        assert_eq!(fns("magic_number", 6), ["S::k"], "{sort:?}: {ai}");
        assert_eq!(fns("violation", 1), ["b"], "{sort:?}: {ai}");
        assert_eq!(fns("violation", 4), ["c", "d"], "{sort:?}: {ai}");
    }
}

/// The details of a violation are its own function's: `json` gave `d` the
/// call of `c`, and `z`, no violation at all, the call of `b`.
#[test]
fn a_violation_carries_its_own_calls() {
    let dir = project();
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let calls = |name: &str| {
        let f = json["functions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("no {name}"));
        let calls = f["calls"].as_array().cloned().unwrap_or_default();
        calls
            .iter()
            .map(|c| c["name"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
    };
    assert!(calls("z").is_empty(), "{json}");
    assert_eq!(calls("m"), ["g"], "{json}");
    assert_eq!(calls("b"), ["g"], "{json}");
    assert_eq!(calls("c"), ["g"], "{json}");
    assert_eq!(calls("d"), ["h"], "{json}");
}

/// The HTML tables say the same: each violation row its own calls.
#[test]
fn the_html_rows_carry_their_own_details() {
    let dir = project();
    let html = run(dir.path(), &["--format", "html"]);
    let row = |name: &str| {
        html.lines()
            .find(|l| l.starts_with(&format!("<tr><td>{name}</td>")) && l.contains("(line"))
            .unwrap_or_else(|| panic!("no row of {name}:\n{html}"))
            .to_string()
    };
    assert!(row("d").contains("h (line 4)"), "{}", row("d"));
    assert!(row("S::m").contains("g (line 6)"), "{}", row("S::m"));
    let magic = html
        .lines()
        .find(|l| l.starts_with("<tr><td>S::k</td>") && l.contains("magic"));
    assert!(
        magic.is_some(),
        "the complexity row of S::k names its number:\n{html}"
    );
    assert!(row("c").contains("g (line 4)"), "{}", row("c"));
}

/// The same for findings that name their item: a dead function, and a
/// method that does not use `self`, each sharing its line with another.
#[test]
fn a_finding_naming_its_item_names_that_function() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let lib = "fn b() -> u8 { 2 } fn a() -> u8 { 1 }\n\
               pub struct A(u8);\n\
               impl A { pub fn a(&self) -> u8 { self.0 } pub fn z(&self) -> u8 { 1 } }\n\
               // qual:api\n\
               pub fn api() -> u8 { a() + A(1).a() + A(2).z() }\n";
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "[test_quality]\nenabled = false\n",
    )
    .unwrap();
    let listed = run(dir.path(), &["--findings"]);
    let line_of = |category: &str| {
        listed
            .lines()
            .find(|l| l.contains(category))
            .unwrap_or_else(|| panic!("no {category}:\n{listed}"))
            .to_string()
    };
    assert!(line_of("DEAD_CODE").ends_with(" in b"), "{listed}");
    assert!(line_of("SLM").ends_with(" in A::z"), "{listed}");
    let ai: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "ai-json"])).unwrap();
    let entries = ai["findings_by_file"]["src/lib.rs"].as_array().unwrap();
    let fn_of = |line: u64| {
        entries
            .iter()
            .filter(|e| e["line"] == line)
            .map(|e| e["fn"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(fn_of(1), ["b"], "{ai}");
    assert_eq!(fn_of(3), ["A::z"], "{ai}");
}

/// `dot` draws a method call through `self` to the method: the analysis
/// says which functions take `self`, and only those are reached by one.
#[test]
fn dot_draws_a_self_call_to_its_method() {
    let dir = project();
    let dot = run(dir.path(), &["--format", "dot"]);
    let id_of = |name: &str| {
        dot.lines()
            .find(|l| l.contains(&format!("[label=\"{name}\\n")))
            .and_then(|l| l.trim().split_once(' '))
            .map(|(id, _)| id.to_string())
            .unwrap_or_else(|| panic!("no node {name}:\n{dot}"))
    };
    let edge = format!("{} -> {};", id_of("S::n"), id_of("S::k"));
    assert!(dot.lines().any(|l| l.trim() == edge), "{edge}:\n{dot}");
}

/// A method of a generic impl is named alike by all its findings: the
/// dead-code check spells it `Foo::alpha`, the analysis `Foo<T>::alpha`.
#[test]
fn findings_of_one_method_name_it_alike() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let lib = "pub struct Foo<T>(T);\n\
               impl<T> Foo<T> {\n\
               fn alpha(&self, x: u8) -> u8 { x * 3 }\n\
               }\n";
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "[test_quality]\nenabled = false\n",
    )
    .unwrap();
    let listed = run(dir.path(), &["--findings"]);
    let owners: std::collections::BTreeSet<&str> = listed
        .lines()
        .filter(|l| on_line(l, 3))
        .filter_map(|l| l.rsplit_once(" in ").map(|(_, name)| name.trim()))
        .collect();
    assert!(listed.contains("DEAD_CODE"), "{listed}");
    assert_eq!(
        owners.into_iter().collect::<Vec<_>>(),
        ["Foo<T>::alpha"],
        "{listed}"
    );
}

/// An untested method is named as its other findings name it, `B::q`, not
/// by the bare name the test-quality check keeps.
#[test]
fn an_untested_method_is_named_with_its_type() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let lib = "pub struct B;\n\
               impl B {\n\
               pub fn q(&self) -> u8 { 2 }\n\
               }\n\
               // qual:api\n\
               pub fn run() -> u8 { B.q() }\n\
               pub fn other() -> u8 { 1 }\n\
               #[cfg(test)]\n\
               mod tests {\n\
               #[test]\n\
               fn runs() { assert_eq!(super::other(), 1); }\n\
               }\n";
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    let listed = run(dir.path(), &["--findings"]);
    let untested: Vec<&str> = listed
        .lines()
        .filter(|l| l.contains("TQ_UNTESTED"))
        .collect();
    assert!(!untested.is_empty(), "{listed}");
    assert!(untested.iter().all(|l| l.ends_with(" in B::q")), "{listed}");
    let ai = run(dir.path(), &["--format", "ai-json"]);
    assert!(ai.contains("\"B::q\""), "{ai}");
}
