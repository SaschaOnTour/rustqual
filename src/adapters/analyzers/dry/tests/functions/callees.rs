use super::*;

#[test]
fn bodies_calling_different_functions_are_not_duplicates() {
    // The manifest shape: a suite runner whose whole meaning is *which*
    // functions it names. Normalising a callee to a positional index made every
    // such runner an exact duplicate of every other one of the same length —
    // and the two checks then pulled against each other, DRY-002 rewarding the
    // spelled-out calls that DRY-001 punished.
    let code = r#"
fn run_audit(s: &S) {
    check_append(s);
    check_rotate(s);
    check_prune(s);
}
fn run_snapshot(s: &S) {
    check_store(s);
    check_load(s);
    check_evict(s);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert!(
        groups.is_empty(),
        "disjoint callees are not the same function: {groups:?}"
    );
}

#[test]
fn bodies_calling_the_same_functions_are_still_duplicates() {
    // The counterpart: keeping the callee names must not blind the check to a
    // real copy. Locals and parameters stay alpha-renamed, so only the names
    // that carry the meaning have to match.
    let code = r#"
fn run_here(store: &S) {
    check_append(store);
    check_rotate(store);
}
fn run_there(other: &S) {
    check_append(other);
    check_rotate(other);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "same callees, same body: {groups:?}");
}

#[test]
fn a_qualified_callee_is_still_dropped_entirely() {
    // Known limit, pinned so it is visible rather than folklore: a
    // multi-segment callee contributes no token at all, so two bodies made of
    // qualified calls to entirely different functions still match. Naming them
    // by their last segment would conflate `Config::default()` with
    // `Summary::default()`, and emitting any token raises the count of every
    // body that calls a qualified function — which shifts what clears
    // `min_tokens`. That is its own change.
    let code = r#"
fn run_audit(s: &S) {
    audit::check_append(s);
    audit::check_rotate(s);
}
fn run_snapshot(s: &S) {
    snapshot::check_store(s);
    snapshot::check_load(s);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "the limit, not the goal: {groups:?}");
}

#[test]
fn a_callback_parameter_is_still_alpha_renamed() {
    // Keeping the callee's name must not reach the case where the callee *is*
    // a local: `f` and `callback` are the same parameter under two spellings,
    // and the promise this check makes about locals and parameters has to hold
    // in call position too. Otherwise two identical higher-order functions
    // drift apart on a rename alone.
    let code = r#"
fn apply_here(f: F, x: u8, y: u8) {
    f(x);
    f(y);
    f(x);
}
fn apply_there(callback: F, x: u8, y: u8) {
    callback(x);
    callback(y);
    callback(x);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "a rename is not a difference: {groups:?}");
}

#[test]
fn a_let_bound_callee_is_still_alpha_renamed() {
    // The same for a local binding, which needs no signature to see.
    let code = r#"
fn run_here() {
    let step = pick();
    step(1);
    step(2);
}
fn run_there() {
    let chosen = pick();
    chosen(1);
    chosen(2);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "{groups:?}");
}

#[test]
fn an_unused_parameter_does_not_shift_the_alpha_indices() {
    // Recognising a binding and handing out its index are two different jobs.
    // Consuming an index per parameter made the numbering depend on how many
    // parameters a function declares — so an extra unused one pushed the
    // callback from 0 to 1 and split two identical bodies apart again.
    let code = r#"
fn apply_here(unused: U, f: F, x: u8) {
    f(x);
    f(x);
    f(x);
}
fn apply_there(callback: F, x: u8) {
    callback(x);
    callback(x);
    callback(x);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "{groups:?}");
}

#[test]
fn a_destructured_callback_parameter_is_a_local_too() {
    // A binding is a binding wherever the pattern puts it — tuple, struct,
    // reference, `@`. Reading only the plain `Pat::Ident` case left every other
    // shape looking like a free function.
    let code = r#"
fn apply_here((f, x): (F, u8)) {
    f(x);
    f(x);
    f(x);
}
fn apply_there((callback, x): (F, u8)) {
    callback(x);
    callback(x);
    callback(x);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert_eq!(groups.len(), 1, "{groups:?}");
}
