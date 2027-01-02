//! The `dead_code` level a package's `[lints]` gives all its targets.

use std::path::Path;

/// What a package's `[lints]` says about `dead_code`, following
/// `lints.workspace = true` to `workspace`'s.
/// Operation: manifest read.
pub(super) fn package_dead_code(manifest: &Path, workspace: Option<&str>) -> Option<String> {
    let text = regular_text(manifest)?;
    let table: toml::Table = text.parse().ok()?;
    let lints = table.get("lints")?;
    let inherits = lints.get("workspace").and_then(toml::Value::as_bool) == Some(true);
    match inherits {
        true => workspace.map(str::to_string),
        false => dead_code_in(lints),
    }
}

/// What `[workspace.lints]` of the workspace manifest in `dir` says.
/// Operation: manifest read.
pub(super) fn workspace_dead_code(dir: &Path) -> Option<String> {
    let text = regular_text(&dir.join("Cargo.toml"))?;
    let table: toml::Table = text.parse().ok()?;
    dead_code_in(table.get("workspace")?.get("lints")?)
}

/// The text of `path` if it is a regular file: a pipe is not opened.
/// Operation: metadata check, then read.
fn regular_text(path: &Path) -> Option<String> {
    let regular = std::fs::metadata(path).ok()?.is_file();
    regular
        .then(|| std::fs::read_to_string(path).ok())
        .flatten()
}

/// The level nothing after it lifts.
const FORBID: &str = "forbid";

/// The levels from the most permissive: at the same `priority`, two
/// spellings of one lint (`dead-code`, `dead_code`; cargo warns about it)
/// give the more permissive, which can only withhold findings.
const LEVELS: [&str; 5] = ["allow", "expect", "warn", "deny", FORBID];

/// The level a lints table gives `dead_code`: its own entry or that of the
/// group `unused` it is in, whichever cargo passes last: the higher
/// `priority`, and at the same one the lint's own entry (cargo passes
/// `--allow=unused --warn=dead_code`). A `forbid` of either stays, as rustc
/// lets nothing lift it.
/// Operation: table reads.
fn dead_code_in(lints: &toml::Value) -> Option<String> {
    let rust = lints.get("rust")?;
    // rustc takes `dead-code` for `dead_code`, and so does cargo.
    let table = rust.as_table()?;
    let rank = |level: &str| LEVELS.iter().position(|l| *l == level);
    let entry = |name: &str| {
        let spelled = |(key, _): &(&String, &toml::Value)| key.replace('-', "_") == name;
        let entries = table.iter().filter(spelled).filter_map(|(_, entry)| {
            let level = entry.as_str().or_else(|| entry.get("level")?.as_str())?;
            let priority = entry.get("priority").and_then(toml::Value::as_integer);
            Some((priority.unwrap_or(0), level.to_string()))
        });
        let order = |(priority, level): &(i64, String)| (*priority, std::cmp::Reverse(rank(level)));
        entries.max_by_key(order)
    };
    match (entry("dead_code"), entry("unused")) {
        (Some((own, level)), Some((group, other))) => Some(match own.cmp(&group) {
            _ if level == FORBID || other == FORBID => FORBID.to_string(),
            std::cmp::Ordering::Less => other,
            std::cmp::Ordering::Greater | std::cmp::Ordering::Equal => level,
        }),
        (found, None) | (None, found) => found.map(|(_, level)| level),
    }
}
