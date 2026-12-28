//! A finding names the function it is about, also where two functions share
//! a line, and whatever order `--sort-by-effort` puts them in. The formats
//! used to look the name up by file and line and took the first match.

use super::run;

/// `a` has too many parameters and `b` mixes logic and calls, on one line;
/// `c` calls `g` and `d` calls `h`, on another.
const LIB: &str = "pub fn a(x: u8, y: u8) {} pub fn b(x: u8) { if x > 1 { g(x); } }\n\
fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\n\
fn h(x: u8) -> u8 { if x > 2 { g(x - 1) } else { x } }\n\
pub fn c(x: u8) { if x > 1 { g(x); } } pub fn d(x: u8) { if x > 2 { h(x); } }\n";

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
                .filter(|l| l.contains(category) && l.contains(&format!("lib.rs:{line} ")))
                .map(|l| l.rsplit(" in ").next().unwrap_or("").trim().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(owner("SRP_PARAMS", "1"), ["a"], "{sort:?}:\n{listed}");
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
        assert_eq!(fns("srp_params", 1), ["a"], "{sort:?}: {ai}");
        assert_eq!(fns("violation", 1), ["b"], "{sort:?}: {ai}");
        assert_eq!(fns("violation", 4), ["c", "d"], "{sort:?}: {ai}");
    }
}

/// The details of a violation are its own function's: `json` gave `d` the
/// call of `c`, and `a`, no violation at all, the call of `b`.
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
    assert!(calls("a").is_empty(), "{json}");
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
    assert!(row("c").contains("g (line 4)"), "{}", row("c"));
}
