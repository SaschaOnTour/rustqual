use std::collections::HashMap;
use std::path::Path;

/// Per-file coverage data extracted from an LCOV file.
#[derive(Debug, Clone, Default)]
pub struct LcovFileData {
    /// How often each function ran: by its symbol and where its record
    /// says it starts, the line (`FN:line,name`, `None` without one) and
    /// the 1-based column (a JSON export's first region; lcov has none). One
    /// symbol at two places is two functions, as a report of short names
    /// writes a free `q` and a method `q`.
    pub functions: HashMap<(String, Option<usize>, Option<usize>), u64>,
    /// Line hit counts: line_number → execution count (from DA:line,count).
    pub line_hits: HashMap<usize, u64>,
}

impl LcovFileData {
    /// Adds another record of the same file: runs add up, as `lcov` merges
    /// them, so what ran in either record ran, whatever the order.
    /// Operation: two folds, no own calls.
    pub(crate) fn absorb(&mut self, other: LcovFileData) {
        other.functions.into_iter().for_each(|(function, hits)| {
            *self.functions.entry(function).or_insert(0) += hits;
        });
        other.line_hits.into_iter().for_each(|(line, hits)| {
            *self.line_hits.entry(line).or_insert(0) += hits;
        });
    }
}

/// One record of a file as it is read: `FN` and `FNDA` name a function by
/// its symbol, and only within one record does the symbol say which line.
#[derive(Default)]
struct Record {
    function_hits: HashMap<String, u64>,
    function_lines: HashMap<String, usize>,
    line_hits: HashMap<usize, u64>,
}

impl Record {
    /// The record's runs, each at the line its `FN` gives.
    /// Operation: one join, no own calls.
    fn into_data(self) -> LcovFileData {
        let lines = self.function_lines;
        let functions = self.function_hits.into_iter().map(|(symbol, hits)| {
            let line = lines.get(&symbol).copied();
            ((symbol, line, None), hits)
        });
        LcovFileData {
            functions: functions.collect(),
            line_hits: self.line_hits,
        }
    }
}

/// Maximum number of comma-separated fields in a DA record (line,count,checksum).
const DA_MAX_FIELDS: usize = 3;

/// Parse and insert an FNDA record: "count,function_name".
/// Operation: string splitting + number parsing.
fn insert_fnda(data: &str, file_data: &mut Record) {
    data.split_once(',')
        .and_then(|(c, n)| c.parse::<u64>().ok().map(|count| (n, count)))
        .iter()
        .for_each(|(name, count)| {
            file_data.function_hits.insert(name.to_string(), *count);
        });
}

/// Parse and insert an FN record: "line,name", or "line,end_line,name" as
/// lcov 2 writes it. The name is the rest, commas and all, as FNDA reads it:
/// a demangled name may hold one (`<impl Foo<A, B>>::bar`).
/// Operation: string splitting + number parsing.
fn insert_fn(data: &str, file_data: &mut Record) {
    let Some((line, rest)) = data.split_once(',') else {
        return;
    };
    let after_end = rest
        .split_once(',')
        .filter(|(end, _)| end.parse::<usize>().is_ok());
    let name = after_end.map_or(rest, |(_, name)| name);
    if let Ok(line) = line.parse::<usize>() {
        file_data.function_lines.insert(name.to_string(), line);
    }
}

/// Parse and insert a DA record: "line_number,count[,checksum]".
/// Operation: string splitting + number parsing.
fn insert_da(data: &str, file_data: &mut Record) {
    let mut parts = data.splitn(DA_MAX_FIELDS, ',');
    let line = parts.next().and_then(|s| s.parse::<usize>().ok());
    let count = parts.next().and_then(|s| s.parse::<u64>().ok());
    line.zip(count).iter().for_each(|(l, c)| {
        file_data.line_hits.insert(*l, *c);
    });
}

/// Parse and insert a record about a function or a line of the current file;
/// any other record says nothing the checks read.
/// Integration: dispatch by the record's tag.
fn insert_record(record: &str, file_data: &mut Record) {
    match record.split_once(':') {
        Some(("FNDA", data)) => insert_fnda(data, file_data),
        Some(("FN", data)) => insert_fn(data, file_data),
        Some(("DA", data)) => insert_da(data, file_data),
        _ => {}
    }
}

/// Parse a coverage report into per-file coverage data: an `llvm-cov`
/// JSON export (`cargo llvm-cov --json`) where the text is one, lcov
/// otherwise.
/// Integration: read, then the reader the content asks for.
pub(crate) fn parse_lcov(path: &Path) -> Result<HashMap<String, LcovFileData>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("it cannot be read: {e}"))?;
    match content.trim_start().starts_with('{') {
        true => super::llvm_json::parse_export(&content),
        false => Ok(parse_lcov_text(&content)),
    }
}

/// Parse the text of an LCOV file.
/// Operation: line-by-line parsing with state machine logic.
fn parse_lcov_text(content: &str) -> HashMap<String, LcovFileData> {
    let mut result: HashMap<String, LcovFileData> = HashMap::new();
    let mut current_file = String::new();
    let mut current_data = Record::default();

    content
        .lines()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .for_each(|trimmed| {
            if let Some(sf) = trimmed.strip_prefix("SF:") {
                current_file = sf.to_string();
                current_data = Record::default();
            } else if trimmed == "end_of_record" && !current_file.is_empty() {
                result
                    .entry(std::mem::take(&mut current_file))
                    .or_default()
                    .absorb(std::mem::take(&mut current_data).into_data());
            } else {
                insert_record(trimmed, &mut current_data);
            }
        });

    // Handle file without trailing end_of_record
    if !current_file.is_empty() {
        let data = current_data.into_data();
        result.entry(current_file).or_default().absorb(data);
    }

    result
}
