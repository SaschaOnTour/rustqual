//! Every output format shows what a function and a file measure and the limit
//! each value is measured against, also below the limit. `json` is the
//! reference: whatever it says about them, every other format says too, field
//! by field, so the formats cannot drift apart again.

#[path = "measured_values/identity.rs"]
mod identity;
#[path = "measured_values/identity_groups.rs"]
mod identity_groups;
#[path = "measured_values/identity_scopes.rs"]
mod identity_scopes;
#[path = "measured_values/identity_tables.rs"]
mod identity_tables;
#[path = "measured_values/notes.rs"]
mod notes;
#[path = "measured_values/owners.rs"]
mod owners;
#[path = "measured_values/records.rs"]
mod records;
#[path = "measured_values/sorted.rs"]
mod sorted;

use std::collections::BTreeMap;

use records::{records_of, Record};
use std::path::Path;
use std::process::Command;

/// Limits that differ from each other, from every value of the fixture and
/// from the function's line, so a value shown under the wrong name fails.
const CONFIG: &str = "\
[complexity]
max_function_lines = 47
max_cognitive = 17
max_cyclomatic = 11
max_nesting_depth = 7

[srp]
max_parameters = 8
file_length = 293
nearly_full = 0.05
";

/// `measured_fn` measures 13 lines, cognitive 5, cyclomatic 4, nesting 2 and
/// 6 parameters; `clone` is a trait method and so has no parameter limit.
const LIB: &str = "\
pub struct Measured;

impl Clone for Measured {
    fn clone(&self) -> Self {
        Measured
    }
}

pub fn measured_fn(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8) -> u8 {
    if a > b {
        if c > d {
            e
        } else {
            f
        }
    } else if e > f {
        a
    } else {
        b
    }
}
";

const FUNCTIONS: [&str; 2] = ["measured_fn", "clone"];
/// `src/lib.rs` has 19 of 293 lines, at least `nearly_full`; `src/roomy.rs`
/// has 1 and is not nearly full.
const FILES: [&str; 2] = ["src/lib.rs", "src/roomy.rs"];
const KEYS: [&str; 5] = ["lines", "cognitive", "cyclomatic", "nesting", "params"];

/// The formats that show only findings, one per entry, and so have no place
/// for a function's values; `github` adds the nearly-full notes.
const FINDINGS_ONLY: [(&str, &[&str]); 2] = [
    ("github", &["--format", "github"]),
    ("findings", &["--findings"]),
];

/// The formats that must show the values, and how to ask for them.
const SHOWING: [(&str, &[&str]); 6] = [
    ("ai-json", &["--format", "ai-json"]),
    ("sarif", &["--format", "sarif"]),
    ("ai", &["--format", "ai"]),
    ("html", &["--format", "html"]),
    ("dot", &["--format", "dot"]),
    ("text", &["--verbose"]),
];

/// A value and the limit it is measured against, if it has one.
type Measure = (u64, Option<u64>);
/// One function's or one file's measures, by name (`lines`, `cognitive`, …).
type Measures = BTreeMap<String, Measure>;

pub(crate) fn run(dir: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .arg(".")
        .arg("--no-fail")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("rustqual runs");
    assert!(output.status.success(), "{args:?} failed: {output:?}");
    String::from_utf8(output.stdout).expect("utf-8 output")
}

pub(crate) fn project() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), LIB).unwrap();
    std::fs::write(dir.path().join("src/roomy.rs"), "pub struct Roomy;\n").unwrap();
    std::fs::write(dir.path().join("rustqual.toml"), CONFIG).unwrap();
    dir
}

/// A file's lines with their limit, and whether it is nearly full.
type FileMeasure = (Measure, bool);

/// What `json` says about each function and each file.
fn reference(dir: &Path) -> (BTreeMap<String, Measures>, BTreeMap<String, FileMeasure>) {
    let json: serde_json::Value = serde_json::from_str(&run(dir, &["--format", "json"])).unwrap();
    let number = |v: &serde_json::Value| v.as_u64();
    let functions = FUNCTIONS.map(|name| {
        let f = json["functions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("json names {name}"));
        let (c, l) = (&f["complexity"], &f["limits"]);
        let fields = [
            ("lines", &c["function_lines"], &l["function_lines"]),
            (
                "cognitive",
                &c["cognitive_complexity"],
                &l["cognitive_complexity"],
            ),
            (
                "cyclomatic",
                &c["cyclomatic_complexity"],
                &l["cyclomatic_complexity"],
            ),
            ("nesting", &c["max_nesting"], &l["max_nesting"]),
            ("params", &f["parameter_count"], &l["parameter_count"]),
        ];
        let measures = fields
            .into_iter()
            .map(|(key, value, limit)| (key.to_string(), (number(value).unwrap(), number(limit))))
            .collect();
        (name.to_string(), measures)
    });
    let files = FILES.map(|path| {
        let file = json["files"]
            .as_array()
            .expect("json has a files section")
            .iter()
            .find(|f| f["file"] == path)
            .unwrap_or_else(|| panic!("json names {path}"));
        let lines = (
            number(&file["production_lines"]).unwrap(),
            number(&file["length_limit"]),
        );
        (
            path.to_string(),
            (lines, file["nearly_full"].as_bool().unwrap()),
        )
    });
    (functions.into_iter().collect(), files.into_iter().collect())
}

#[test]
fn json_has_the_reference_values_with_their_limits() {
    let dir = project();
    let (functions, files) = reference(dir.path());
    let measured: Measures = [
        ("lines", (13, Some(47))),
        ("cognitive", (5, Some(17))),
        ("cyclomatic", (4, Some(11))),
        ("nesting", (2, Some(7))),
        ("params", (6, Some(8))),
    ]
    .into_iter()
    .map(|(key, measure)| (key.to_string(), measure))
    .collect();
    assert_eq!(functions["measured_fn"], measured);
    assert_eq!(functions["clone"]["params"], (0, None));
    assert_eq!(files["src/lib.rs"], ((19, Some(293)), true));
    assert_eq!(files["src/roomy.rs"], ((1, Some(293)), false));
}

#[test]
fn every_format_shows_what_json_shows() {
    let dir = project();
    let (functions, files) = reference(dir.path());
    for (format, args) in SHOWING {
        let output = run(dir.path(), args);
        let records = records_of(format, &output);
        for (name, expected) in &functions {
            let shown = shown_function(&records, name)
                .unwrap_or_else(|e| panic!("{format}: {name}: {e}\n{output}"));
            assert_eq!(&shown, expected, "{format} shows {name} wrongly:\n{output}");
        }
        for (path, expected) in &files {
            let shown = shown_file(&records, path)
                .unwrap_or_else(|e| panic!("{format}: {path}: {e}\n{output}"));
            assert_eq!(&shown, expected, "{format} shows {path} wrongly:\n{output}");
        }
    }
}

#[test]
fn the_findings_only_formats_show_no_values() {
    let dir = project();
    for (format, args) in FINDINGS_ONLY {
        let output = run(dir.path(), args);
        assert!(!output.trim().is_empty(), "{format} printed nothing");
        // `github` writes the nearly-full notes, and with them a file's length.
        let file_length = (format == "findings").then_some("293");
        for limit in ["47", "17", "/11"].into_iter().chain(file_length) {
            assert!(
                !output.contains(limit),
                "{format} is findings-only: {output}"
            );
        }
    }
}

/// A new format has to say which kind it is. The list is the one the parser
/// reads, as its error for an unknown format gives it.
#[test]
fn every_format_is_either_showing_or_findings_only() {
    let refused = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args(["--format", "no-such-format"])
        .output()
        .expect("rustqual runs");
    let error = String::from_utf8(refused.stderr).unwrap();
    let listed = error
        .lines()
        .find_map(|line| line.split_once("Expected: "))
        .unwrap_or_else(|| panic!("the error lists the formats: {error}"))
        .1;
    let known: Vec<&str> = SHOWING
        .iter()
        .chain(FINDINGS_ONLY.iter())
        .map(|(name, _)| *name)
        .chain(["json"])
        .collect();
    let formats: Vec<&str> = listed.split(',').map(str::trim).collect();
    assert!(formats.len() >= 8, "{formats:?}");
    for format in formats {
        assert!(known.contains(&format), "{format} is in neither list");
    }
}

/// The one record of `name` that carries measures, as `json` names them.
fn shown_function(records: &[Record], name: &str) -> Result<Measures, String> {
    let of_name = |r: &&Record| {
        let label = r.get("fn").or_else(|| r.get("function"));
        label.is_some_and(|l| l.contains(name)) && r.contains_key("cognitive")
    };
    let found: Vec<&Record> = records.iter().filter(of_name).collect();
    let [record] = found.as_slice() else {
        return Err(format!("{} records with measures", found.len()));
    };
    KEYS.iter()
        .map(|key| Ok((key.to_string(), measure(record, key)?)))
        .collect()
}

fn shown_file(records: &[Record], path: &str) -> Result<FileMeasure, String> {
    let of_file = |r: &&Record| {
        r.get("file").is_some_and(|f| f == path)
            && r.contains_key("lines")
            && !r.contains_key("cognitive")
    };
    let found: Vec<&Record> = records.iter().filter(of_file).collect();
    let [record] = found.as_slice() else {
        return Err(format!("{} records of the file", found.len()));
    };
    let flag = record
        .get("nearly_full")
        .ok_or(format!("no nearly_full in {record:?}"))?;
    let nearly_full = match flag.as_str() {
        "true" | "yes" => true,
        "false" | "" => false,
        other => return Err(format!("nearly_full: {other:?}")),
    };
    Ok((measure(record, "lines")?, nearly_full))
}

/// `key` with its limit: two columns `key` and `key_max`, or one `value/limit`.
fn measure(record: &Record, key: &str) -> Result<Measure, String> {
    let value = record.get(key).ok_or(format!("no {key} in {record:?}"))?;
    let number = |s: &str| s.parse::<u64>().map_err(|_| format!("{key}: {s:?}"));
    let limit = |s: &str| (s != "null").then(|| number(s)).transpose();
    match record.get(&format!("{key}_max")) {
        Some(max) => Ok((number(value)?, limit(max)?)),
        None => match value.split_once('/') {
            Some((v, l)) => Ok((number(v)?, Some(number(l)?))),
            None => Ok((number(value)?, None)),
        },
    }
}
