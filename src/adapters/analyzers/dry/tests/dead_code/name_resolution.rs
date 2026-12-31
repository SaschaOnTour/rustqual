use super::*;

#[test]
fn a_qualified_call_may_reach_a_binding_in_its_module_known_limit() {
    // `m::perform()` calls `m`'s own function; the crate-root rename
    // `use n::work as perform` is unrelated. But `m::perform` would look the
    // same if `m` held a `pub use n::work as perform`, and by bare name the
    // two are one — so the last segment of a module-qualified path is a head,
    // and `work` stays alive. The limit errs toward a missed finding.
    let code =
        "mod m { pub fn perform() { let x = 1; } }\nmod n { pub fn work() { let x = 1; } }\n\
        use n::work as perform;\nfn main() { m::perform(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        !found.iter().any(|w| w.function_name() == "work"),
        "{found:?}"
    );
}

#[test]
fn a_module_qualifier_is_not_a_call_of_a_same_named_function() {
    // `facade::perform()` calls `perform`; the `facade` in front of it is a
    // module, and a function can never sit there. Recording the qualifier as
    // a call hid a dead `fn facade` — and, worse, made TQ-003 report it as an
    // untested function with production callers.
    let code = "mod facade { pub fn perform() { let x = 1; } }\nfn facade() { let x = 1; }\n\
        fn main() { facade::perform(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        found.iter().any(|w| w.function_name() == "facade"),
        "{found:?}"
    );
}

#[test]
fn a_metavariable_is_not_a_call_of_a_same_named_function() {
    // `$f()` in a `macro_rules!` definition applies whatever the invocation
    // passes; the `f` in it is a metavariable, not the function `f`. Reading
    // it as a call hid a dead `fn f` — and, since TQ-003 and the marker check
    // read the same set, turned it into an "untested" finding and a spent
    // `qual:api`.
    let code = "fn f() { let x = 1; }\nmacro_rules! run { ($f:path) => { $f() }; }\nfn main() {}";
    let found = dead_code_warnings(&parse(code));
    assert!(found.iter().any(|w| w.function_name() == "f"), "{found:?}");
}

#[test]
fn a_binding_a_metavariable_would_create_is_not_seen_known_limit() {
    // rustqual does not expand macros. A transcriber is read where it parses
    // as written; `pub use crate::real as $name` does not, and the `Alias`
    // that `expose!(Alias)` would bind never exists for the analysis, so
    // `Alias()` reaches nothing and `real` reads as uncalled. Code a macro
    // *generates* is outside the grain — like `include!` and proc macros —
    // and `qual:api` on `real` is the documented answer.
    let code = "pub fn real() { let x = 1; }\n\
        macro_rules! expose { ($name:ident) => { pub use crate::real as $name; }; }\nexpose!(Alias);\n\
        fn main() { Alias(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        found.iter().any(|w| w.function_name() == "real"),
        "{found:?}"
    );
}

#[test]
fn a_use_of_a_local_type_may_be_a_use_of_a_crate_known_limit() {
    // `struct lower; use lower as API;` — here the alias names the type, and
    // `API::perform()` is an associated function, so rustc has `work` unused.
    // But `use lower as API` reads the same when `lower` is an external
    // crate and the struct sits in another module, and the head rule cannot
    // tell the two apart, so the ambiguity goes to *module*: `perform` is a
    // head, the unrelated rename is consumed, `work` stays alive. A missed
    // finding; TQ-003 does not inherit it, since it reads the unwidened set.
    let code = "struct lower;\nimpl lower { pub fn perform() { let x = 1; } }\nuse lower as API;\n\
        mod other { pub fn work() { let x = 1; } }\nuse other::work as perform;\nfn main() { API::perform(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        !found.iter().any(|w| w.function_name() == "work"),
        "{found:?}"
    );
}

#[test]
fn an_associated_function_is_not_a_renamed_import() {
    // `Type::perform()` is an associated function; nothing a `use` bound can
    // sit behind a CamelCase qualifier, so the rename stays unconsumed.
    let code = "struct Type;\nimpl Type { pub fn perform() { let x = 1; } }\n\
        mod n { pub fn work() { let x = 1; } }\nuse n::work as perform;\nfn main() { Type::perform(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        found.iter().any(|w| w.function_name() == "work"),
        "{found:?}"
    );
}

#[test]
fn a_rename_serves_every_caller_of_its_name_known_limit() {
    // Renames resolve by bare name, the grain of the whole call graph: `use
    // inner::dead as run` in one module and a call to a *different* `run` in
    // another pool, exactly as two functions named `run` already do. Scoping
    // this needs a resolver that knows which `run` a call site sees, which
    // rustqual does not have. The limit errs toward a missed finding.
    let code = "mod inner { pub fn dead() { let x = 1; } }\n\
        mod a { use crate::inner::dead as run; }\n\
        mod b { fn run() { let x = 1; } pub fn go() { run(); } }\n\
        fn main() { b::go(); }";
    let found = dead_code_warnings(&parse(code));
    assert!(
        !found.iter().any(|w| w.function_name() == "dead"),
        "{found:?}"
    );
}
