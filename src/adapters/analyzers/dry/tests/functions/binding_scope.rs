use super::*;

#[test]
fn a_let_binding_is_not_in_scope_in_its_own_initializer() {
    // `let load = load();` shadows a function with a local of the same name,
    // and the call on the right is the *function* — the binding does not exist
    // yet. Treating it as the local made two bodies that call different
    // functions look identical again.
    let code = r#"
fn run_here() {
    let load = load();
    consume(load);
    consume(load);
}
fn run_there() {
    let save = save();
    consume(save);
    consume(save);
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert!(
        groups.is_empty(),
        "different functions on the right: {groups:?}"
    );
}

#[test]
fn a_binding_leaves_scope_with_its_block() {
    // The set of locals is not a growing pile: a name bound inside a block is
    // gone afterwards, so a later call to a *function* of that name is a
    // function again. Over-approximating "this is a local" is the direction
    // that invents duplicates.
    let code = r#"
fn run_here() {
    { let load = 1; consume(load); }
    load();
    load();
}
fn run_there() {
    { let save = 1; consume(save); }
    save();
    save();
}
"#;
    let groups = duplicates(&parse(code), &low_threshold_config());
    assert!(groups.is_empty(), "{groups:?}");
}

/// Two bodies of the same shape whose only difference is which free function
/// they call. Any scope leak that turns that call into a local makes them
/// duplicates — which is what these cases are for.
fn differ_only_in_callee(shape: &str) -> Vec<DuplicateGroup> {
    let code = format!(
        "fn run_here() {{ {} }}\nfn run_there() {{ {} }}",
        shape.replace("NAME", "load"),
        shape.replace("NAME", "save")
    );
    duplicates(&parse(&code), &low_threshold_config())
}

#[test]
fn a_for_binding_is_not_in_scope_in_the_iterator_expression() {
    // `for load in load()` iterates what the *function* returns; the loop
    // variable does not exist yet on the right of `in`.
    let groups = differ_only_in_callee("for NAME in NAME() { consume(1); consume(2); }");
    assert!(groups.is_empty(), "{groups:?}");
}

#[test]
fn a_for_binding_does_not_outlive_its_loop() {
    // It was bound *before* the body's snapshot was taken, so restoring the
    // block put it back rather than removing it.
    let groups = differ_only_in_callee("for NAME in [1] { consume(NAME); }\nNAME();\nNAME();");
    assert!(groups.is_empty(), "{groups:?}");
}

#[test]
fn a_match_arm_binding_stays_in_its_arm() {
    // Arms are alternatives, not a sequence: what one binds is not in scope in
    // the next, nor after the match.
    let groups = differ_only_in_callee(
        "match pick() { Some(NAME) => consume(1), None => consume(2) }\nNAME();\nNAME();",
    );
    assert!(groups.is_empty(), "{groups:?}");
}

#[test]
fn a_closure_parameter_stays_in_its_closure() {
    let groups = differ_only_in_callee("let f = |NAME| consume(NAME);\nNAME();\nNAME();");
    assert!(groups.is_empty(), "{groups:?}");
}

#[test]
fn an_if_let_binding_stays_in_its_branch() {
    // `if let Some(load) = load()` — the call on the right is the function, and
    // the binding covers the then-branch only, not the `else` and not what
    // follows.
    let groups = differ_only_in_callee(
        "if let Some(v) = NAME() { consume(v); } else { consume(2); }\nNAME();",
    );
    assert!(groups.is_empty(), "{groups:?}");
}

#[test]
fn a_while_let_binding_stays_in_its_loop() {
    // `while let Some(load) = next()` binds for the loop body only. The `for`
    // case was wrapped and this one was not, so the name survived the loop and
    // the call after it read as the local.
    let groups =
        differ_only_in_callee("while let Some(NAME) = next() { consume(NAME); }\nNAME();\nNAME();");
    assert!(groups.is_empty(), "{groups:?}");
}
