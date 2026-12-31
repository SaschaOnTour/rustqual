//! `main` is a program's entry point only where the compiler looks for it:
//! a function of that name declared in a body is a helper like any other
//! (#89 R3-16).

use super::{dead_and_stale, test_reach::untested};

/// An unused local `main` is dead, as an unused local `helper` is.
#[test]
fn a_local_main_nobody_calls_is_dead() {
    for name in ["main", "helper"] {
        let code = format!("// qual:api\npub fn run() -> u8 {{\n    fn {name}() {{}}\n    1\n}}\n");
        assert_eq!(dead_and_stale(&code), (1, 0), "{name}");
    }
}

/// A local `main` production calls and no test reaches is untested.
#[test]
fn a_local_main_no_test_reaches_is_untested() {
    for name in ["main", "helper"] {
        let code = format!(
            "fn run(x: u8) -> u8 {{\n    fn {name}(x: u8) -> u8 {{ if x > 1 {{ x }} else {{ 0 }} }}\n    {name}(x)\n}}\n\
             fn other() -> u8 {{ 1 }}\nfn main() {{ let _ = run(2) + other(); }}\n\
             #[test] fn unit() {{ assert_eq!(other(), 1); }}\n"
        );
        let found = untested(&code);
        assert!(found.contains(&name.to_string()), "{name}: {found:?}");
    }
}
