//! An `llvm-cov` JSON export (`cargo llvm-cov --json`), read into the shape
//! of an lcov report. What it has beyond lcov is where each function starts,
//! the column included: two functions on one line are told apart by that
//! alone, where lcov leaves only their symbols.

use std::collections::HashMap;

use serde_json::Value;

use super::lcov::LcovFileData;

/// The fields of a region: start line, start column, end line, end column,
/// count, file, expanded file, kind.
const REGION_FILE: usize = 5;
const REGION_KIND: usize = 7;
/// A region of code, not a macro expansion, a skipped or a gap region.
const CODE_REGION: u64 = 0;

/// The fields of a segment: line, column, count, has a count, starts a
/// region, is a gap.
const SEGMENT_COUNT: usize = 2;
const SEGMENT_HAS_COUNT: usize = 3;
const SEGMENT_ENTRY: usize = 4;
const SEGMENT_GAP: usize = 5;

/// One step of a file's coverage: from here on the count holds.
struct Segment {
    line: usize,
    count: u64,
    has_count: bool,
    entry: bool,
    gap: bool,
}

/// The export as per-file data: each function at the start of its first
/// region of code in its own file, each line with its count. An export
/// without functions (`--summary-only`) is an error, not a report of
/// nothing.
/// Operation: JSON traversal, own calls in closures.
pub(crate) fn parse_export(content: &str) -> Result<HashMap<String, LcovFileData>, String> {
    let export: Value = serde_json::from_str(content)
        .map_err(|e| format!("the JSON export does not parse: {e}"))?;
    let with_runs = |data: &Value| data["functions"].is_array();
    let exports = export["data"].as_array().into_iter().flatten();
    if !exports.clone().any(with_runs) {
        return Err("the JSON export holds no functions (made with --summary-only?)".into());
    }
    let (of_lines, of_function) = (line_hits, function_start);
    let mut result: HashMap<String, LcovFileData> = HashMap::new();
    for data in exports {
        // `--ignore-filename-regex` leaves a file's functions in place:
        // only those of the files this entry reports on count.
        let mut reported = std::collections::HashSet::new();
        for file in data["files"].as_array().into_iter().flatten() {
            let Some(name) = file["filename"].as_str() else {
                continue;
            };
            reported.insert(name.to_string());
            let line_hits = of_lines(&file["segments"]);
            let functions = HashMap::new();
            let entry = result.entry(name.to_string()).or_default();
            entry.absorb(LcovFileData {
                functions,
                line_hits,
            });
        }
        for function in data["functions"].as_array().into_iter().flatten() {
            let Some((file, symbol, line, column)) = of_function(function) else {
                continue;
            };
            if !reported.contains(&file) {
                continue;
            }
            let count = function["count"].as_u64().unwrap_or(0);
            let key = (symbol, Some(line), Some(column));
            let entry = result.entry(file).or_default();
            *entry.functions.entry(key).or_insert(0) += count;
        }
    }
    Ok(result)
}

/// A function's file, symbol and start: the earliest region of code in the
/// first file it names, which is its own.
/// Operation: minimum over the regions.
fn function_start(function: &Value) -> Option<(String, String, usize, usize)> {
    let file = function["filenames"].as_array()?.first()?.as_str()?;
    let symbol = function["name"].as_str()?;
    let field = |region: &Vec<Value>, at: usize| region.get(at).and_then(Value::as_u64);
    let start = function["regions"]
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .filter(|r| field(r, REGION_FILE) == Some(0) && field(r, REGION_KIND) == Some(CODE_REGION))
        .filter_map(|r| Some((field(r, 0)? as usize, field(r, 1)? as usize)))
        .min()?;
    Some((file.to_string(), symbol.to_string(), start.0, start.1))
}

/// The count of each line, as `llvm-cov` gives a line one for lcov
/// (`LineCoverageStats`): a line is mapped where a counted region starts on
/// it or one carries over from above, unless a skipped region starts it;
/// its count is the largest of the region starting on it and the one
/// carried over.
/// Operation: one pass over the segments.
fn line_hits(segments: &Value) -> HashMap<usize, u64> {
    let flag = |s: &Vec<Value>, at: usize| s.get(at).and_then(Value::as_bool).unwrap_or(false);
    let segments: Vec<Segment> = segments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .filter_map(|s| {
            Some(Segment {
                line: s.first()?.as_u64()? as usize,
                count: s.get(SEGMENT_COUNT)?.as_u64()?,
                has_count: flag(s, SEGMENT_HAS_COUNT),
                entry: flag(s, SEGMENT_ENTRY),
                gap: flag(s, SEGMENT_GAP),
            })
        })
        .collect();
    let starts_region = |s: &&Segment| !s.gap && s.has_count && s.entry;
    let mut hits = HashMap::new();
    let mut carried: Option<&Segment> = None;
    let mut at = 0;
    let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
        return hits;
    };
    for line in first.line..=last.line {
        let from = at;
        while segments.get(at).is_some_and(|s| s.line == line) {
            at += 1;
        }
        let on_line = &segments[from..at];
        let starting: Vec<&Segment> = on_line.iter().filter(starts_region).collect();
        let skipped = on_line.first().is_some_and(|s| !s.has_count && s.entry);
        let mapped = !skipped && (carried.is_some_and(|c| c.has_count) || !starting.is_empty());
        if mapped {
            let over = carried.map_or(0, |c| c.count);
            let count = starting.iter().map(|s| s.count).fold(over, u64::max);
            hits.insert(line, count);
        }
        if let Some(last_here) = on_line.last() {
            carried = Some(last_here);
        }
    }
    hits
}
