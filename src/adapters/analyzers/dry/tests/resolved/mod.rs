pub(crate) mod indexed;

mod builds;
mod changed_code;
mod findings;
mod forms;
mod gaps;
mod names_in_question;
mod one_of_several;
mod open_in_tests;
mod ordinary;
mod uses;

use crate::adapters::analyzers::dry::resolved::{Declaration, Resolved, Verdict};
use crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths;
use crate::adapters::source::scip::ScipIndex;
use indexed::{indexed, Indexed};
use std::collections::HashSet;

/// Without a look at the fields.
fn resolved_of(
    index: &ScipIndex,
    parsed: &[(String, String, syn::File)],
    tests: &HashSet<String>,
    declared: &[Declaration<'_>],
) -> Resolved {
    let roots = crate::adapters::shared::crate_roots::CrateRoots::of_parsed(parsed, None);
    Resolved::of(
        index,
        (parsed, tests),
        &Default::default(),
        declared,
        &roots,
    )
}

/// The verdict on what is declared as `name` in the first file.
fn verdict_on(code: &Indexed, name: &str) -> Verdict {
    let tests = collect_cfg_test_file_paths(&code.parsed);
    let (path, source, _) = &code.parsed[0];
    let declares = |line: &str| {
        let words: Vec<&str> = line
            .split(|c: char| !c.is_alphanumeric() && !"_#".contains(c))
            .collect();
        let kinds = ["fn", "struct", "enum", "const", "type"];
        words
            .windows(2)
            .any(|w| kinds.contains(&w[0]) && w[1] == name)
    };
    let line = source.lines().position(declares).expect("a declaration") + 1;
    // Where the name stands after its keyword, in characters.
    let text = source.lines().nth(line - 1).unwrap_or_default();
    let starts_name = |(at, _): &(usize, char)| {
        let rest: String = text.chars().skip(*at).collect();
        let before = text.chars().take(*at).collect::<String>();
        rest.starts_with(name) && before.ends_with(' ')
    };
    let column = text
        .char_indices()
        .enumerate()
        .map(|(i, (_, c))| (i, c))
        .find(starts_name);
    let declaration = (path.as_str(), (line, column.map_or(0, |(i, _)| i)), name);
    let resolved = resolved_of(&code.index, &code.parsed, &tests, &[declaration]);
    resolved.verdict(declaration)
}

/// The verdict on `name` in `b/src/lib.rs`, used as `a/src/lib.rs` does.
fn verdict(name: &str, b: &str, a: &str) -> Verdict {
    let code = indexed(&[("b/src/lib.rs", b), ("a/src/lib.rs", a)]);
    verdict_on(&code, name)
}
