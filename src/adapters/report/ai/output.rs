//! AI output envelope helpers: group entries by file + project orphan
//! suppressions to JSON entries.

use serde_json::{json, Value};

const GLOBAL_FILE_KEY: &str = "<workspace>";

pub(super) fn group_by_file(entries: Vec<Value>) -> Value {
    let mut map = serde_json::Map::new();
    for mut entry in entries {
        let file_key = entry["file"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(GLOBAL_FILE_KEY)
            .to_string();
        if let Value::Object(ref mut o) = entry {
            o.remove("file");
        }
        let bucket = map
            .entry(file_key)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(arr) = bucket {
            arr.push(entry);
        }
    }
    Value::Object(map)
}

pub(super) fn orphan_suppression_entries(
    orphans: &[crate::domain::findings::OrphanSuppression],
) -> Vec<Value> {
    orphans
        .iter()
        .map(|w| {
            let dims: Vec<String> = w.dimensions.iter().map(|d| d.to_string()).collect();
            let scope = if dims.is_empty() {
                "<all>".to_string()
            } else {
                dims.join(",")
            };
            let spec = w.marker_spec(&scope);
            let word = w.kind.status_word();
            let detail = match &w.reason {
                Some(r) => format!("{word} orphan suppression for {spec} — {r}"),
                None => format!("{word} orphan suppression for {spec}"),
            };
            json!({
                "file": w.file,
                "category": "orphan_suppression",
                "kind": w.kind.json_kind(),
                "line": w.line,
                "column": null,
                "fn": "",
                "detail": detail,
            })
        })
        .collect()
}

/// Add what `json` shows besides the findings: the summary as `json` writes
/// it, and each non-empty data section.
pub(super) fn add_data_sections(
    value: &mut Value,
    summary: &crate::report::Summary,
    sections: [(&str, Vec<Value>); 3],
) {
    let summary = crate::adapters::report::json::build_summary(summary);
    value["summary"] = serde_json::to_value(summary).unwrap_or_default();
    for (key, rows) in sections.into_iter().filter(|(_, rows)| !rows.is_empty()) {
        value[key] = Value::Array(rows);
    }
}

/// What every run reports first: the version, the number of findings,
/// how `untested` was answered, and whether an index was left unused.
pub(super) fn header(coverage_mode: &str, index_not_used: bool, total: usize) -> Value {
    let mut value = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "findings": total,
        // How `untested` was answered. "measured" means a coverage report
        // said a test ran the function; "call-graph-only" means it was
        // inferred, and inference cannot follow a macro rustqual does not
        // expand, a trait object, or generated code. A consumer deciding
        // whether to delete something needs to know which it is holding.
        "coverage": coverage_mode,
    });
    if index_not_used {
        value["index_not_used"] = json!(true);
    }
    value
}
