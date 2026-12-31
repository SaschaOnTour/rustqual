//! Module keys: a module's identity is its crate root plus its logical path,
//! written `root|a::b`.

/// The absolute module paths a `use` prefix may resolve to.
/// Operation: head-segment dispatch, no own calls.
pub(super) fn candidate_paths(mod_path: &[String], prefix: &[String]) -> Vec<Vec<String>> {
    let local = |rest: &[String]| {
        let mut p = mod_path.to_vec();
        p.extend_from_slice(rest);
        p
    };
    match prefix.first().map(String::as_str) {
        Some("crate") => vec![prefix[1..].to_vec()],
        Some("self") => vec![local(&prefix[1..])],
        Some("super") => {
            let climbs = prefix.iter().take_while(|s| s.as_str() == "super").count();
            let mut climbed = mod_path.to_vec();
            climbed.truncate(mod_path.len().saturating_sub(climbs));
            climbed.extend_from_slice(&prefix[climbs..]);
            vec![climbed]
        }
        _ => vec![local(prefix), prefix.to_vec()],
    }
}

/// A module's identity: its crate root plus its logical path, so two workspace
/// crates with the same module names stay distinct.
/// Operation: string join, no own calls.
pub(super) fn module_key(root: &str, path: &[String]) -> String {
    format!("{root}|{}", path.join("::"))
}

/// A module key `root|a::b` as root and path.
/// Operation: string split.
pub(super) fn module_of_key(key: &str) -> super::Module {
    let (root, path) = key.split_once('|').unwrap_or((key, ""));
    let segments = path.split("::").filter(|s| !s.is_empty());
    (root.to_string(), segments.map(String::from).collect())
}
