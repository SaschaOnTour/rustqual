//! An `llvm-cov` JSON export written for a test, as the coverage
//! integration tests share it.

/// One `data` entry of an export about `file`: each function as `(symbol,
/// line, 1-based column, hits)` where its header starts, each line as
/// `(line, hits)`, no other line mapped.
pub fn entry(
    file: &str,
    functions: &[(&str, usize, usize, u64)],
    lines: &[(usize, u64)],
) -> String {
    let segment = |(line, count): &(usize, u64)| {
        format!("[{line},1,{count},true,true,false],[{line},999,0,false,false,false]")
    };
    let segments: Vec<String> = lines.iter().map(segment).collect();
    with_segments(file, functions, &segments.join(","))
}

/// One `data` entry of an export about `file` with the functions as in
/// `entry` and `segments` as `llvm-cov` writes them: line, 1-based column
/// in bytes, count, has a count, starts a region, is a gap.
pub fn with_segments(
    file: &str,
    functions: &[(&str, usize, usize, u64)],
    segments: &str,
) -> String {
    let function = |(name, line, column, count): &(&str, usize, usize, u64)| {
        format!(
            r#"{{"name":"{name}","count":{count},"filenames":["{file}"],"regions":[[{line},{column},{line},{},{count},0,0,0]]}}"#,
            column + 1
        )
    };
    let functions: Vec<String> = functions.iter().map(function).collect();
    format!(
        r#"{{"files":[{{"filename":"{file}","segments":[{segments}]}}],"functions":[{}]}}"#,
        functions.join(",")
    )
}

/// An export of `entries`.
pub fn export(entries: &[String]) -> String {
    format!(r#"{{"data":[{}]}}"#, entries.join(","))
}
