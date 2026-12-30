//! An `llvm-cov` JSON export (`cargo llvm-cov --json`), the one coverage
//! report rustqual reads. It says where each function starts, the column
//! included, so a run is placed by its position alone: two functions on one
//! line, a `cfg` twin, a macro's namesake are told apart without reading a
//! symbol. LCOV gives a line and a symbol only, and which function wrote a
//! symbol depends on the build (`cfg`, `#[no_mangle]`, `#[export_name]`,
//! macros); ten review rounds found a wrong owner for every rule over it,
//! so it is no longer read.

use std::collections::HashMap;

use serde_json::Value;

/// What a report says about one file.
#[derive(Debug, Clone, Default)]
pub struct FileCoverage {
    /// How often a function ran, by where it starts: line and 1-based column
    /// (in bytes as read, in characters once `coverage_paths` has the
    /// source). The instances of a generic function start at one place and
    /// add up; `None` where one of them has a count that cannot be read,
    /// since the sum is unknown then and no zero is made up.
    pub functions: HashMap<(usize, usize), Option<u64>>,
    /// How often each line ran.
    pub line_hits: HashMap<usize, u64>,
    /// How often the code from each place on ran, up to the next place:
    /// line and 1-based column (bytes as read, characters once
    /// `coverage_paths` has the source), `None` where no region counts it
    /// (between regions, a gap). Sorted by place.
    pub places: Vec<Counted>,
}

/// A place (line, 1-based column) and the count of the code from there on.
pub type Counted = ((usize, usize), Option<u64>);

/// Adds `count` to `sum`; unknown once either is.
/// Operation: option arithmetic.
pub(crate) fn add(sum: &mut Option<u64>, count: Option<u64>) {
    *sum = sum.zip(count).map(|(a, b)| a.saturating_add(b));
}

impl FileCoverage {
    /// Adds another record of the same file: runs add up, so what ran in
    /// either record ran, whatever the order.
    /// Operation: two folds, no own calls.
    pub(crate) fn absorb(&mut self, other: FileCoverage) {
        other.functions.into_iter().for_each(|(start, hits)| {
            add(self.functions.entry(start).or_insert(Some(0)), hits);
        });
        other.line_hits.into_iter().for_each(|(line, hits)| {
            *self.line_hits.entry(line).or_insert(0) += hits;
        });
        self.places = merged(&self.places, &other.places);
    }

    /// The 1-based column `llvm-cov` gives in bytes, counted in characters as
    /// the analysis counts them (`Größe` is five characters, seven bytes). A
    /// run at a column that is no place in `source` is dropped: the report is
    /// of another version of the file there, and no run is better than a
    /// guessed one. For the same reason one such counted place drops them all,
    /// since each counts up to the next: what is left is the lines' counts.
    /// Operation: one pass over the runs and the places.
    pub(crate) fn in_characters(&mut self, source: &str) {
        // rustc and `syn` leave a byte-order mark out of line 1.
        let lines: Vec<&str> = source.trim_start_matches('\u{feff}').lines().collect();
        let counted = |(line, column): (usize, usize)| -> Option<(usize, usize)> {
            let text = lines.get(line.checked_sub(1)?)?;
            let before = text.get(..column.checked_sub(1)?)?;
            Some((line, before.chars().count() + 1))
        };
        let functions = std::mem::take(&mut self.functions);
        for (start, hits) in functions {
            if let Some(start) = counted(start) {
                add(self.functions.entry(start).or_insert(Some(0)), hits);
            }
        }
        let places: Option<Vec<_>> = self
            .places
            .iter()
            .map(|(place, count)| Some((counted(*place)?, *count)))
            .collect();
        self.places = places.unwrap_or_default();
    }

    /// Whether code from `from` up to `to` (lines, 1-based columns) ran: a
    /// region starting there with a count above 0.
    /// Operation: a range search.
    pub(crate) fn runs_within(&self, from: (usize, usize), to: (usize, usize)) -> bool {
        let start = self.places.partition_point(|(place, _)| *place < from);
        let mut inside = self.places[start..].iter();
        let mut inside = inside.by_ref().take_while(|(place, _)| *place < to);
        inside.any(|(_, count)| count.is_some_and(|c| c > 0))
    }

    /// How often the code at `at` (line, 1-based column) ran: the count of
    /// the last place at or before it, `None` where no region counts it.
    /// Operation: binary search.
    pub(crate) fn count_at(&self, at: (usize, usize)) -> Option<u64> {
        count_in(&self.places, at)
    }
}

/// The count at `at` in `places`.
/// Operation: binary search.
fn count_in(places: &[Counted], at: (usize, usize)) -> Option<u64> {
    let after = places.partition_point(|(place, _)| *place <= at);
    places.get(after.checked_sub(1)?)?.1
}

/// Two records of one file as one: at every place either names, the
/// counts of both added up, `None` where neither counts it.
/// Operation: one pass over the places of both.
fn merged(first: &[Counted], second: &[Counted]) -> Vec<Counted> {
    let mut at: Vec<(usize, usize)> = first.iter().chain(second).map(|(p, _)| *p).collect();
    at.sort_unstable();
    at.dedup();
    let both = |place: (usize, usize)| match (count_in(first, place), count_in(second, place)) {
        (None, None) => None,
        (one, other) => Some(one.unwrap_or(0) + other.unwrap_or(0)),
    };
    at.into_iter().map(|place| (place, both(place))).collect()
}

/// What to write instead, where a report is no JSON export.
const AN_EXPORT: &str = "write llvm-cov's JSON export instead: \
    `cargo llvm-cov --json --output-path coverage.json`, or \
    `llvm-cov export` of the profile; LCOV is no longer read";

/// Whether the report `path` holds as `text` can be a JSON export: its text
/// starts an object. Checked before the analysis, so a run handed an LCOV
/// file stops instead of losing its measurement to a warning nobody reads.
/// Operation: a test of the first character that is no blank.
pub(crate) fn check_text(path: &str, text: &str) -> Result<(), String> {
    let start = text.trim_start();
    // Bytes that are no UTF-8 were read as U+FFFD: a shell that writes
    // UTF-16 (`> coverage.json` in Windows PowerShell 5) gives them.
    let no_utf8 = match start.starts_with('\u{FFFD}') {
        true => " (it is no UTF-8 text: write it with `--output-path`, not through a shell)",
        false => "",
    };
    match start.starts_with('{') {
        true => Ok(()),
        false => Err(format!(
            "the coverage report {path} is no JSON export{no_utf8}; {AN_EXPORT}"
        )),
    }
}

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
/// region of code in its own file, each line with its count. Anything else,
/// an LCOV file or an export without functions (`--summary-only`), is an
/// error, not a report of nothing.
/// Operation: JSON traversal, own calls in closures.
pub(crate) fn parse_export(content: &str) -> Result<HashMap<String, FileCoverage>, String> {
    if !content.trim_start().starts_with('{') {
        return Err(format!("it is no JSON export; {AN_EXPORT}"));
    }
    let export: Value = serde_json::from_str(content)
        .map_err(|e| format!("the JSON export does not parse: {e}"))?;
    let with_runs = |data: &Value| data["functions"].is_array();
    let exports = export["data"].as_array().into_iter().flatten();
    if !exports.clone().any(with_runs) {
        return Err("the JSON export holds no functions (made with --summary-only?)".into());
    }
    let (of_lines, of_function, of_places) = (line_hits, function_start, counted_places);
    let mut result: HashMap<String, FileCoverage> = HashMap::new();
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
            let places = of_places(&file["segments"]);
            let functions = HashMap::new();
            let entry = result.entry(name.to_string()).or_default();
            entry.absorb(FileCoverage {
                functions,
                line_hits,
                places,
            });
        }
        for function in data["functions"].as_array().into_iter().flatten() {
            let Some((file, start)) = of_function(function) else {
                continue;
            };
            if !reported.contains(&file) {
                continue;
            }
            // A count that cannot be read is no zero: it makes the sum at
            // its place unknown, whatever another instance there counts.
            let count = function["count"].as_u64();
            let entry = result.entry(file).or_default();
            add(entry.functions.entry(start).or_insert(Some(0)), count);
        }
    }
    Ok(result)
}

/// A function's file and start: the earliest region of code in the first
/// file it names, which is its own.
/// Operation: minimum over the regions.
fn function_start(function: &Value) -> Option<(String, (usize, usize))> {
    let file = function["filenames"].as_array()?.first()?.as_str()?;
    let field = |region: &Vec<Value>, at: usize| region.get(at).and_then(Value::as_u64);
    let start = function["regions"]
        .as_array()?
        .iter()
        .filter_map(Value::as_array)
        .filter(|r| field(r, REGION_FILE) == Some(0) && field(r, REGION_KIND) == Some(CODE_REGION))
        .filter_map(|r| Some((field(r, 0)? as usize, field(r, 1)? as usize)))
        .min()?;
    Some((file.to_string(), start))
}

/// The count from each segment's place on, as `llvm-cov` shows a column:
/// a segment without a count (or one that cannot be read), or one of a gap
/// between regions, counts nothing there.
/// Operation: one pass over the segments.
fn counted_places(segments: &Value) -> Vec<Counted> {
    let flag = |s: &Vec<Value>, at: usize| s.get(at).and_then(Value::as_bool).unwrap_or(false);
    let mut places: Vec<Counted> = segments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .filter_map(|s| {
            let place = (s.first()?.as_u64()? as usize, s.get(1)?.as_u64()? as usize);
            let counted = flag(s, SEGMENT_HAS_COUNT) && !flag(s, SEGMENT_GAP);
            // A count that cannot be read counts nothing: dropping the
            // segment would stretch the one before over its code.
            let count = s.get(SEGMENT_COUNT).and_then(Value::as_u64);
            Some((place, count.filter(|_| counted)))
        })
        .collect();
    places.sort_by_key(|(place, _)| *place);
    places
}

/// The segments of a file as the line counts read them.
/// Operation: one pass over the JSON.
fn read_segments(segments: &Value) -> Vec<Segment> {
    let flag = |s: &Vec<Value>, at: usize| s.get(at).and_then(Value::as_bool).unwrap_or(false);
    segments
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .filter_map(|s| {
            // A count that cannot be read counts nothing, as `has_count`
            // false: dropping the segment would carry the one before on.
            let count = s.get(SEGMENT_COUNT).and_then(Value::as_u64);
            Some(Segment {
                line: s.first()?.as_u64()? as usize,
                count: count.unwrap_or(0),
                has_count: flag(s, SEGMENT_HAS_COUNT) && count.is_some(),
                entry: flag(s, SEGMENT_ENTRY),
                gap: flag(s, SEGMENT_GAP),
            })
        })
        .collect()
}

/// The count of each line, as `llvm-cov` gives a line one
/// (`LineCoverageStats`): a line is mapped where a counted region starts on
/// it or one carries over from above, unless a skipped region starts it;
/// its count is the largest of the region starting on it and the one
/// carried over.
/// Operation: one pass over the segments.
fn line_hits(segments: &Value) -> HashMap<usize, u64> {
    let segments = read_segments(segments);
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
