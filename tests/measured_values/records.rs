//! Each format's output as records, one per table row, JSON object or node,
//! so the test can compare them field by field.

use std::collections::BTreeMap;

use super::{FILES, KEYS};

/// One row of a format: a table row, a JSON object, a node, by column.
pub type Record = BTreeMap<String, String>;

pub fn records_of(format: &str, output: &str) -> Vec<Record> {
    match format {
        "ai-json" | "sarif" => {
            let mut records = Vec::new();
            json_records(&serde_json::from_str(output).unwrap(), &mut records);
            records
        }
        "ai" => toon_records(output),
        "html" => html_records(output),
        _ => line_records(&strip_ansi(output)),
    }
}

/// Every JSON object, with its plain values as text.
fn json_records(value: &serde_json::Value, out: &mut Vec<Record>) {
    match value {
        serde_json::Value::Object(map) => {
            let plain = map.iter().filter(|(_, v)| !v.is_object() && !v.is_array());
            let text = |v: &serde_json::Value| v.as_str().map_or(v.to_string(), str::to_string);
            out.push(plain.map(|(k, v)| (k.clone(), text(v))).collect());
            map.values().for_each(|v| json_records(v, out));
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| json_records(v, out)),
        _ => {}
    }
}

/// The rows of every TOON table: a `[n]{a,b,…}:` header and `n` rows below it.
fn toon_records(output: &str) -> Vec<Record> {
    let mut records = Vec::new();
    let mut lines = output.lines();
    while let Some(line) = lines.next() {
        let Some(columns) = line
            .trim()
            .strip_suffix("}:")
            .and_then(|h| h.split_once("]{"))
        else {
            continue;
        };
        let rows: usize = columns.0.trim_start_matches('[').parse().unwrap();
        let names: Vec<&str> = columns.1.split(',').collect();
        for row in lines.by_ref().take(rows) {
            let cells = toon_cells(row.trim());
            records.push(names.iter().map(|n| n.to_string()).zip(cells).collect());
        }
    }
    records
}

fn toon_cells(row: &str) -> Vec<String> {
    let (mut cells, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    for c in row.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => cells.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    cells.push(cell);
    cells
}

/// The rows of every HTML table, keyed by their lower-cased column headers.
fn html_records(output: &str) -> Vec<Record> {
    let between = |text: &str, open: &str, close: &str| -> Vec<String> {
        text.split(open)
            .skip(1)
            .filter_map(|s| s.split_once(close).map(|(cell, _)| cell.to_string()))
            .collect()
    };
    let column = |header: String| match header.to_lowercase().as_str() {
        "parameters" => "params".to_string(),
        "production lines" => "lines".to_string(),
        "nearly full" => "nearly_full".to_string(),
        other => other.to_string(),
    };
    output
        .split("<table>")
        .skip(1)
        .flat_map(|table| {
            let headers: Vec<String> = between(table, "<th>", "</th>")
                .into_iter()
                .map(column)
                .collect();
            let rows = between(table, "<tr><td>", "</tr>");
            rows.into_iter().map(move |row| {
                let cells = format!("<td>{row}");
                let cells = between(&cells, "<td>", "</td>");
                headers.clone().into_iter().zip(cells).collect()
            })
        })
        .collect()
}

/// A line that writes `key value/limit` pairs is a function; one that writes
/// a file path before a `lines/limit` pair is that file, nearly full if the
/// line says so.
fn line_records(output: &str) -> Vec<Record> {
    let token = |rest: &str| -> String {
        rest.chars()
            .take_while(|c| c.is_ascii_digit() || *c == '/')
            .collect()
    };
    output
        .lines()
        .filter_map(|line| {
            let pairs: Record = KEYS
                .iter()
                .filter_map(|key| {
                    let (_, rest) = line.split_once(&format!("{key} "))?;
                    Some((key.to_string(), token(rest))).filter(|(_, t)| !t.is_empty())
                })
                .collect();
            if !pairs.is_empty() {
                let mut record = pairs;
                record.insert("fn".into(), line.to_string());
                return Some(record);
            }
            let (file, rest) = FILES
                .iter()
                .find_map(|f| Some((f, line.split_once(f)?.1)))?;
            let lines = token(rest.trim_start());
            let nearly_full = line.contains("nearly full").to_string();
            lines.contains('/').then(|| {
                Record::from([
                    ("file".into(), file.to_string()),
                    ("lines".into(), lines),
                    ("nearly_full".into(), nearly_full),
                ])
            })
        })
        .collect()
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            chars.by_ref().find(|c| c.is_ascii_alphabetic());
        } else {
            out.push(c);
        }
    }
    out
}
