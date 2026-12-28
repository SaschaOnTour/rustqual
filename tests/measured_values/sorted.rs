//! `--sort-by-effort` reorders the functions; their values go with them.

use super::run;

/// Two functions of one name on one line: a trivial one and a violation.
/// Sorting by effort puts the violation first, and each row keeps its own
/// values.
#[test]
fn sorting_by_effort_keeps_each_function_with_its_values() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let lib = "pub struct A;\npub trait T1 { fn f(&self); }\npub trait T2 { fn f(&self, x: u8) -> u8; }\n\
               impl T1 for A { fn f(&self) {} } impl T2 for A { fn f(&self, x: u8) -> u8 { if x > 0 { g(x) } else { 0 } } }\n\
               fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\n\
               fn h(x: u8) -> u8 { if x > 2 { g(x - 1) } else { x } }\n";
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    for args in [&["--verbose"][..], &["--verbose", "--sort-by-effort"][..]] {
        let output = run(dir.path(), args);
        let row = |class: &str| {
            output
                .lines()
                .find(|l| l.contains(class) && l.contains("A::f"))
                .unwrap_or_else(|| panic!("{args:?}: no {class} row:\n{output}"))
                .to_string()
        };
        assert!(row("TRIVIAL").contains("params 0"), "{args:?}:\n{output}");
        assert!(row("VIOLATION").contains("params 1"), "{args:?}:\n{output}");
    }
}
