//! A finding says which function it is about by where that function's name
//! stands: file, line and column. Two functions can share a line, never the
//! place of their name, so a finding sitting on a shared line, or inside a
//! body, is still named after its own function, in every format.

use super::run;

pub(super) fn project(lib: &str, config: &str) -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(dir.path().join("rustqual.toml"), config).unwrap();
    dir
}

/// Whether a `--findings` row stands on `line` of `src/lib.rs`, whatever its
/// column.
pub(super) fn on_line(row: &str, line: usize) -> bool {
    let rest = row.trim_start().strip_prefix(&format!("src/lib.rs:{line}"));
    rest.is_some_and(|r| r.starts_with(':') || r.starts_with(' '))
}

/// The functions `--findings` names for `category` at `line`, sorted; an
/// empty string for a finding that names none.
pub(super) fn owners(listed: &str, category: &str, line: usize) -> Vec<String> {
    let mut found: Vec<String> = listed
        .lines()
        .filter(|l| on_line(l, line))
        .filter(|l| l.split_whitespace().nth(1) == Some(category))
        .map(|l| match l.rsplit_once("  in ") {
            Some((_, name)) => name.trim().to_string(),
            None => String::new(),
        })
        .collect();
    found.sort();
    found
}

/// Checks that `--findings` on `lib` names, for each (category, line), the
/// functions given.
pub(super) fn assert_named(lib: &str, config: &str, expected: &[(&str, usize, &[&str])]) {
    let dir = project(lib, config);
    let listed = run(dir.path(), &["--findings"]);
    for (category, line, names) in expected {
        assert_eq!(owners(&listed, category, *line), *names, "{listed}");
    }
}

/// The `ai-json` entries of `category` at `line`, as (fn, detail), sorted.
pub(super) fn ai_entries(
    dir: &std::path::Path,
    category: &str,
    line: u64,
) -> Vec<(String, String)> {
    let ai: serde_json::Value = serde_json::from_str(&run(dir, &["--format", "ai-json"])).unwrap();
    let mut found: Vec<(String, String)> = ai["findings_by_file"]["src/lib.rs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["category"] == category && e["line"] == line)
        .map(|e| {
            let text = |key: &str| e[key].as_str().unwrap_or("").to_string();
            (text("fn"), text("detail"))
        })
        .collect();
    found.sort();
    found
}

const DUPLICATES: &str = "[test_quality]\nenabled = false\n\
                          [duplicates]\nmin_lines = 1\nmin_tokens = 10\nmin_statements = 3\n";

/// `a` and `b` are twins on one line: each duplicate and each fragment is
/// named after its own participant, and `ai` names the partner on that line.
#[test]
fn twins_on_one_line_are_each_named_after_themselves() {
    let body = "{ let y = x * 3 + 7; let z = y * y - x; if z > 100 { z / 2 } else { z + y } }";
    let lib = format!(
        "// qual:api\npub fn a(x: u32) -> u32 {body} pub fn b(x: u32) -> u32 {body}\n\
         // qual:api\npub fn c() -> u32 {{ b(1) }}\n"
    );
    let dir = project(&lib, DUPLICATES);
    let listed = run(dir.path(), &["--findings"]);
    assert_eq!(owners(&listed, "DUPLICATE", 2), ["a", "b"], "{listed}");
    assert_eq!(owners(&listed, "FRAGMENT", 2), ["a", "b"], "{listed}");
    let duplicates = ai_entries(dir.path(), "duplicate", 2);
    let named: Vec<&str> = duplicates.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(named, ["a", "b"], "{duplicates:?}");
    assert!(
        duplicates.iter().all(|(_, d)| d.contains("src/lib.rs:2")),
        "each names its partner on the same line: {duplicates:?}"
    );
    let fragments = ai_entries(dir.path(), "fragment", 2);
    assert_eq!(fragments.len(), 2, "{fragments:?}");
    assert!(
        fragments.iter().all(|(_, d)| d.contains("(src/lib.rs:2:")),
        "each fragment names its partner on the same line: {fragments:?}"
    );
}

/// Two groups whose places share their lines (`a`/`b` and `c`/`d`, two
/// functions per line) stay two groups in every format that lists groups.
#[test]
fn two_groups_on_the_same_lines_stay_apart() {
    let one = "{ let y = x * 3 + 7; let z = y * y - x; if z > 100 { z / 2 } else { z + y } }";
    let two = "{ let p = x + 11; let q = p * p * p; let r = q % 13; r - p }";
    let lib = format!(
        "// qual:api\npub fn a(x: u32) -> u32 {one} pub fn c(x: u32) -> u32 {two}\n\
         // qual:api\npub fn b(x: u32) -> u32 {one} pub fn d(x: u32) -> u32 {two}\n"
    );
    let dir = project(&lib, DUPLICATES);
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let names = |section: &str| -> Vec<Vec<String>> {
        let groups = json[section].as_array().cloned().unwrap_or_default();
        let mut found: Vec<Vec<String>> = groups
            .iter()
            .map(|g| {
                let entries = g["entries"].as_array().cloned().unwrap_or_default();
                let mut names: Vec<String> = entries
                    .iter()
                    .map(|e| {
                        let name = e.get("name").unwrap_or(&e["function_name"]);
                        name.as_str().unwrap_or("").to_string()
                    })
                    .collect();
                names.sort();
                names
            })
            .collect();
        found.sort();
        found
    };
    let pairs = vec![
        vec!["a".to_string(), "b".to_string()],
        vec!["c".to_string(), "d".to_string()],
    ];
    assert_eq!(names("duplicates"), pairs, "{json}");
    assert_eq!(names("fragments"), pairs, "{json}");
    let html = run(dir.path(), &["--format", "html"]);
    for heading in ["<strong>Fragment 2</strong>", "<strong>Group 2</strong>"] {
        assert!(html.contains(heading), "html lists {heading}:\n{html}");
    }
}

/// A fragment of a generic method is named as the method's other findings
/// name it, not after an item that starts on the fragment's first line.
#[test]
fn a_fragment_is_named_after_the_method_it_stands_in() {
    let lib = "pub struct G<T>(T);\n\
               impl<T> G<T> {\n\
               // qual:api\n\
               pub fn m(&self, x: u32) -> u32 {\n\
               fn e() {} let p = x + 1; let q = p * x; let r = q - p; let s = r + q; s\n\
               }\n\
               }\n\
               // qual:api\n\
               pub fn other(x: u32) -> u32 {\n\
               let p = x + 1; let q = p * x; let r = q - p; let s = r + q; s * 2\n\
               }\n";
    let expected: &[(&str, usize, &[&str])] =
        &[("FRAGMENT", 5, &["G<T>::m"]), ("FRAGMENT", 10, &["other"])];
    assert_named(lib, DUPLICATES, expected);
}

/// A repeated match is named after the function it stands in, wherever on
/// its lines the match is, and not after another function on its line; in a
/// method with its type, after a nested function in the body still after the
/// function it stands in.
#[test]
fn a_repeated_match_is_named_after_its_function() {
    let arms = "match e { E::One => 1, E::Two => 2, E::Three => 3 }";
    let lib = format!(
        "pub enum E {{ One, Two, Three }}\n\
         // qual:api\npub fn first(e: &E) -> u8 {{ {arms} }}\n\
         // qual:api\npub fn second(e: &E) -> u8 {{\n    {arms}\n}}\n\
         // qual:api\npub fn aa(e: &E) -> u8 {{ 0 }} pub fn zz(e: &E) -> u8 {{ {arms} }}\n\
         pub struct W;\nimpl W {{\n\
         // qual:api\npub fn m(&self, e: &E) -> u8 {{ {arms} }}\n}}\n\
         // qual:api\npub fn outer(e: &E) -> u8 {{ fn inner() {{}} inner(); {arms} }}\n"
    );
    let expected: &[(&str, usize, &[&str])] = &[
        ("REPEATED_MATCH", 3, &["first"]),
        ("REPEATED_MATCH", 6, &["second"]),
        ("REPEATED_MATCH", 9, &["zz"]),
        ("REPEATED_MATCH", 13, &["W::m"]),
        ("REPEATED_MATCH", 16, &["outer"]),
    ];
    assert_named(&lib, "[test_quality]\nenabled = false\n", expected);
}

/// A boilerplate finding about a method is named after it, each of three on
/// one line; one about an `impl` names no function, also where a function
/// shares its line.
#[test]
fn a_boilerplate_finding_names_its_method_or_none() {
    let lib = "pub struct S { a: u8, b: u8 }\n// qual:api\n\
               impl S { pub fn get_a(&self) -> u8 { self.a } pub fn get_b(&self) -> u8 { self.b } \
               pub fn set_a(&mut self, v: u8) { self.a = v; } }\n\
               pub struct W(u8);\n// qual:api\n\
               impl From<u8> for W { fn from(v: u8) -> Self { W(v) } } pub fn near() -> W { W::from(1) }\n\
               // qual:api\npub fn make() -> S { S { a: 1, b: 2 } }\n";
    let expected: &[(&str, usize, &[&str])] = &[
        ("BOILERPLATE", 3, &["S::get_a", "S::get_b", "S::set_a"]),
        ("BOILERPLATE", 6, &[""]),
    ];
    assert_named(lib, "[test_quality]\nenabled = false\n", expected);
}

/// A finding about a whole struct or a whole module names no function, also
/// where a function shares its line.
#[test]
fn a_finding_about_no_function_names_none() {
    let lib = "use std::collections::*; pub fn wild() -> HashMap<u8, u8> { HashMap::new() }\n\
               pub struct S { pub a: u8, pub b: u8 } pub fn near() -> u8 { 1 }\n\
               impl S { pub fn ga(&self) -> u8 { self.a } pub fn gb(&self) -> u8 { self.b } }\n\
               // qual:api\npub fn api() -> u8 { let s = S { a: 1, b: 2 }; \
               s.ga() + s.gb() + near() + wild().len() as u8 }\n";
    let config = "[test_quality]\nenabled = false\n\
                  [srp]\nmax_fields = 1\nmax_methods = 1\nlcom4_threshold = 1\nsmell_threshold = 0.1\n";
    let expected: &[(&str, usize, &[&str])] = &[("WILDCARD", 1, &[""]), ("SRP_STRUCT", 2, &[""])];
    assert_named(lib, config, expected);
}

/// An untested method is named with its type in every format that names a
/// function, also beside an untested free function of its bare name on its
/// line; so is the method that does not use `self`.
#[test]
fn an_untested_method_is_named_with_its_type_everywhere() {
    let lib = "pub struct B;\n\
               impl B { pub fn q(&self) -> u8 { 2 } } pub fn q() -> u8 { 3 }\n\
               // qual:api\n\
               pub fn run() -> u8 { B.q() + q() + other() }\n\
               pub fn other() -> u8 { 1 }\n\
               #[cfg(test)]\n\
               mod tests {\n\
               #[test]\n\
               fn runs() { assert_eq!(super::other(), 1); }\n\
               }\n";
    let dir = project(lib, "");
    let listed = run(dir.path(), &["--findings"]);
    assert_eq!(owners(&listed, "TQ_UNTESTED", 2), ["B::q", "q"], "{listed}");
    assert_eq!(owners(&listed, "SRP_STRUCTURAL", 2), ["B::q"], "{listed}");
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let mut tq: Vec<&str> = json["tq_warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["kind"] == "untested")
        .filter_map(|w| w["function_name"].as_str())
        .collect();
    tq.sort_unstable();
    assert_eq!(tq, ["B::q", "q"], "{json}");
    assert_eq!(json["structural_warnings"][0]["name"], "B::q", "{json}");
    let untested = ai_entries(dir.path(), "untested", 2);
    let named: Vec<&str> = untested.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(named, ["B::q", "q"], "{untested:?}");
    let html_row = |name: &str| {
        format!("<tr><td>{name}</td><td>src/lib.rs</td><td>2</td><td><span class=\"tag tag-warning\">TQ-003")
    };
    let shown = [
        ("github", "tq/untested: B::q\n".to_string()),
        ("github", "tq/untested: q\n".to_string()),
        ("github", "SLM: 'B::q'".to_string()),
        ("sarif", "\"tq/untested: B::q\"".to_string()),
        ("sarif", "\"tq/untested: q\"".to_string()),
        ("html", html_row("B::q")),
        ("html", html_row("q")),
        ("html", "SLM</span></td><td>B::q</td>".to_string()),
    ];
    for (format, text) in shown {
        let out = run(dir.path(), &["--format", format]);
        assert!(out.contains(&text), "{format} shows {text}:\n{out}");
    }
}

const TWO_METHODS: &str = "pub struct A(pub u8);\n\
    pub trait T1 { fn f(&self) -> u8; }\n\
    pub trait T2 { fn f(&self) -> u8; }\n\
    fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\n\
    fn h(x: u8) -> u8 { if x > 2 { g(x - 1) } else { x } }\n\
    impl T1 for A { fn f(&self) -> u8 { if self.0 > 1 { g(self.0) } else { 0 } } } \
    impl T2 for A { fn f(&self) -> u8 { if self.0 > 1 { if self.0 > 5 { \
    if self.0 > 9 { h(self.0) } else { 2 } } else { 1 } } else { 0 } } }\n";

/// `TWO_METHODS` with a cognitive limit only T2's `f` exceeds.
fn two_methods() -> tempfile::TempDir {
    project(
        TWO_METHODS,
        "[test_quality]\nenabled = false\n[complexity]\nmax_cognitive = 4\n",
    )
}

/// Two trait impls give `A::f` twice on one line: `json` tells them apart by
/// the column of their name and gives each its own calls.
#[test]
fn two_methods_of_one_name_on_one_line_keep_their_own_calls_in_json() {
    let dir = two_methods();
    let json: serde_json::Value =
        serde_json::from_str(&run(dir.path(), &["--format", "json"])).unwrap();
    let mut fs: Vec<&serde_json::Value> = json["functions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["name"] == "f" && f["line"] == 6)
        .collect();
    fs.sort_by_key(|f| f["column"].as_u64());
    assert_eq!(fs.len(), 2, "{json}");
    // `impl T1 for A { fn f`: the name is the 20th character, 1-based.
    assert_eq!(fs[0]["column"], 20, "{json}");
    assert!(
        fs[0]["column"].as_u64() < fs[1]["column"].as_u64(),
        "{json}"
    );
    let calls = |f: &serde_json::Value| -> Vec<String> {
        let calls = f["calls"].as_array().cloned().unwrap_or_default();
        calls
            .iter()
            .map(|c| c["name"].as_str().unwrap_or("").to_string())
            .collect()
    };
    assert_eq!(calls(fs[0]), ["g"], "{json}");
    assert_eq!(calls(fs[1]), ["h"], "{json}");
}

/// In `html` each of the two `A::f` keeps its own violation row and only
/// the one that exceeds the limit has a complexity row.
#[test]
fn two_methods_of_one_name_on_one_line_keep_their_own_rows_in_html() {
    let dir = two_methods();
    let html = run(dir.path(), &["--format", "html"]);
    let rows = |marker: &str| -> Vec<&str> {
        html.lines()
            .filter(|l| l.starts_with("<tr><td>A::f</td>") && l.contains(marker))
            .collect()
    };
    let violations = rows("class=\"severity-");
    assert_eq!(violations.len(), 2, "two violation rows:\n{html}");
    let with = |callee: &str| violations.iter().filter(|r| r.contains(callee)).count();
    assert_eq!(
        (with("g (line 6)"), with("h (line 6)")),
        (1, 1),
        "{violations:?}"
    );
    // Only T2's `f` (cognitive 6, cyclomatic 4, nesting 3) exceeds the limit.
    let complex = rows("cognitive complexity");
    assert_eq!(complex.len(), 1, "one complexity row:\n{html}");
    assert!(
        complex[0].contains("<td>6</td><td>4</td><td>3</td>"),
        "{}",
        complex[0]
    );
}
