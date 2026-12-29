use std::collections::HashMap;
use std::path::Path;

/// Per-file coverage data extracted from an LCOV file.
#[derive(Debug, Clone, Default)]
pub struct LcovFileData {
    /// Function hit counts: function_name → execution count (from FNDA:count,name).
    pub function_hits: HashMap<String, u64>,
    /// The line each function starts at: symbol → line (from FN:line,name).
    pub function_lines: HashMap<String, usize>,
    /// Line hit counts: line_number → execution count (from DA:line,count).
    pub line_hits: HashMap<usize, u64>,
}

impl LcovFileData {
    /// Adds another record of the same file: runs add up, as `lcov` merges
    /// them, so what ran in either record ran, whatever the order.
    /// Operation: three folds, no own calls.
    pub(crate) fn absorb(&mut self, other: LcovFileData) {
        other.function_hits.into_iter().for_each(|(name, hits)| {
            *self.function_hits.entry(name).or_insert(0) += hits;
        });
        other.line_hits.into_iter().for_each(|(line, hits)| {
            *self.line_hits.entry(line).or_insert(0) += hits;
        });
        self.function_lines.extend(other.function_lines);
    }
}

/// Maximum number of comma-separated fields in a DA record (line,count,checksum).
const DA_MAX_FIELDS: usize = 3;

/// Parse and insert an FNDA record: "count,function_name".
/// Operation: string splitting + number parsing.
fn insert_fnda(data: &str, file_data: &mut LcovFileData) {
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
fn insert_fn(data: &str, file_data: &mut LcovFileData) {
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
fn insert_da(data: &str, file_data: &mut LcovFileData) {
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
fn insert_record(record: &str, file_data: &mut LcovFileData) {
    match record.split_once(':') {
        Some(("FNDA", data)) => insert_fnda(data, file_data),
        Some(("FN", data)) => insert_fn(data, file_data),
        Some(("DA", data)) => insert_da(data, file_data),
        _ => {}
    }
}

/// Parse an LCOV file into per-file coverage data.
/// Operation: line-by-line parsing with state machine logic.
pub(crate) fn parse_lcov(path: &Path) -> Result<HashMap<String, LcovFileData>, String> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read LCOV file {}: {e}", path.display()))?;

    let mut result: HashMap<String, LcovFileData> = HashMap::new();
    let mut current_file = String::new();
    let mut current_data = LcovFileData::default();

    content
        .lines()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .for_each(|trimmed| {
            if let Some(sf) = trimmed.strip_prefix("SF:") {
                current_file = sf.to_string();
                current_data = LcovFileData::default();
            } else if trimmed == "end_of_record" && !current_file.is_empty() {
                result
                    .entry(std::mem::take(&mut current_file))
                    .or_default()
                    .absorb(std::mem::take(&mut current_data));
            } else {
                insert_record(trimmed, &mut current_data);
            }
        });

    // Handle file without trailing end_of_record
    if !current_file.is_empty() {
        result.entry(current_file).or_default().absorb(current_data);
    }

    Ok(result)
}
