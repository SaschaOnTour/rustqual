//! A marker on a declaration whose name starts with `_`: such a type is
//! exempt from the dead-type check already, unless the marker speaks for a
//! field of it.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::OrphanSuppression;

fn orphans(code: &str) -> Vec<OrphanSuppression> {
    let syntax = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    run_analysis(parsed, &Config::default())
        .findings
        .orphan_suppressions
}

#[test]
fn a_marker_on_a_type_named_with_an_underscore_changes_nothing() {
    for marker in ["qual:api", "qual:test_helper"] {
        for item in [
            "pub struct _X;",
            "pub enum _X {}",
            "pub type _X = u8;",
            "pub const _X: u8 = 0;",
        ] {
            let found = orphans(&format!("// {marker}\n{item}\n"));
            let reason = found
                .first()
                .and_then(|o| o.reason.clone())
                .unwrap_or_default();
            assert!(
                reason.contains("already exempt"),
                "{marker} {item}: {found:?}"
            );
        }
    }
    // The marker may excuse the public field.
    let found = orphans("// qual:api\npub struct _X { pub v: u8 }\n");
    assert!(found.is_empty(), "{found:?}");
}
