//! Where each piece of logic is evaluated, which TQ-005 asks a coverage
//! report about.

use crate::adapters::analyzers::iosp::classify::{classify_function, Declared};
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

/// Where each piece of logic of `code`'s fn `f` is evaluated, as (kind,
/// shown line, evaluated at), under `strict_error_propagation` so `?` counts.
fn evaluated_in(code: &str) -> Vec<(String, usize, (usize, usize))> {
    let syntax = syn::parse_file(code).unwrap();
    let scope = ProjectScope::from_files(&[("test.rs", &syntax)]);
    let mut config = Config::default();
    config.strict_error_propagation = true;
    let syn::Item::Fn(f) = &syntax.items[0] else {
        panic!("no fn")
    };
    let declared = Declared {
        name: "f",
        parent_type: None,
        sig: &f.sig,
        outer: &[],
    };
    let (_, metrics, _) = classify_function(&f.block, &config, &scope, declared);
    let logic = metrics.unwrap().logic_occurrences;
    logic.into_iter().map(|l| (l.kind, l.line, l.at)).collect()
}

/// `llvm-cov` counts no keyword of an `if` or a `match` and counts a `?` in
/// the region of its way out, so each is asked where its evaluation starts:
/// the condition (the scrutinee of an `if let`), the scrutinee, the
/// iterator, the first statement of a `loop`, the expression in front of the
/// `?`, the left operand. The line shown stays the keyword's.
#[test]
fn logic_is_evaluated_where_its_expression_starts() {
    let code = "fn f(a: u8, s: &str) -> Option<u8> {\n    if let Some(x) = s.parse::<u8>().ok() { return Some(x); }\n    let _m = match a { 0 => 1, _ => 2 };\n    for _ in 0..a { let _b = a == 1; }\n    loop { let _ = a; break; }\n    let v: u8 = s\n        .parse().ok()?;\n    Some(a * v)\n}\n";
    let found = evaluated_in(code);
    let at = |kind: &str| {
        let hit = found.iter().find(|(k, _, _)| k == kind);
        hit.map(|(_, line, at)| (*line, *at)).unwrap()
    };
    assert_eq!(at("if"), (2, (2, 21)));
    assert_eq!(at("match"), (3, (3, 19)));
    assert_eq!(at("for"), (4, (4, 13)));
    assert_eq!(at("comparison"), (4, (4, 29)));
    assert_eq!(at("loop"), (5, (5, 11)));
    assert_eq!(at("?"), (7, (6, 16)));
    assert_eq!(at("arithmetic"), (8, (8, 9)));
}

/// A `loop` is evaluated at its first statement that runs: a function it
/// declares first runs when called, with a count of its own.
#[test]
fn a_loop_is_evaluated_at_its_first_statement_that_is_no_item() {
    let code = "fn f(a: u8) -> u8 {\n    loop {\n        fn helper() -> u8 { 1 }\n        let _ = a;\n        break helper();\n    }\n}\n";
    let found = evaluated_in(code);
    assert_eq!(found, vec![("loop".to_string(), 2, (4, 8))]);
}

/// What test-only code records is dropped with its place, so each piece of
/// production logic keeps its own place.
#[test]
fn test_only_logic_takes_its_place_along() {
    let code = "fn f(a: u8) -> u8 {\n    #[cfg(test)]\n    let _ = a == 1;\n    if a > 2 { 1 } else { 0 }\n}\n";
    let found = evaluated_in(code);
    let kinds: Vec<_> = found
        .iter()
        .map(|(k, line, at)| (k.as_str(), *line, *at))
        .collect();
    assert_eq!(kinds, vec![("if", 4, (4, 7)), ("comparison", 4, (4, 7))]);
}

/// A `while` is evaluated at its condition, a `while let` at its scrutinee:
/// `llvm-cov` counts neither keyword nor the `let`.
#[test]
fn a_while_is_evaluated_at_its_condition() {
    let code = "fn f(mut v: Vec<u8>) {\n    while v.len() > 2 { v.pop(); }\n    while let Some(_) = v.pop() {}\n}\n";
    let found = evaluated_in(code);
    let whiles: Vec<_> = found.iter().filter(|(k, _, _)| k == "while").collect();
    assert_eq!(
        whiles,
        [
            &("while".to_string(), 2, (2, 10)),
            &("while".to_string(), 3, (3, 24)),
        ]
    );
}
