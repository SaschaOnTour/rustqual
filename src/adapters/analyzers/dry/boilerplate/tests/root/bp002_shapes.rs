//! BP-002 for the shapes a write-only `fmt` body takes besides the writes:
//! delegation by a method call and an `Ok(())` after the writes.

use super::*;

/// Whether BP-002 reports a `Display` whose `fmt` body is `body`, with
/// `accepted` as the house idioms.
fn reported(body: &str, accepted: &[&str]) -> bool {
    let code = format!(
        "use std::fmt;\nstruct Id(u8);\nimpl fmt::Display for Id {{\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {{\n        {body}\n    }}\n}}\n"
    );
    let config = BoilerplateConfig {
        accepted_display_idioms: accepted.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    };
    let found = detect_boilerplate(&parse(&code), &config);
    found.iter().any(|f| f.pattern_id == "BP-002")
}

/// `self.0.fmt(f)` hands the work to the field's `Display`: trivial, and the
/// `delegation` idiom; a `fmt` call with another argument, or on a method
/// of another name, writes somewhere else.
#[test]
fn delegation_by_a_method_call_is_the_delegation_idiom() {
    assert!(reported("self.0.fmt(f)", &[]));
    assert!(!reported("self.0.fmt(f)", &["delegation"]));
    assert!(reported("self.0.fmt(f)", &["write_str"]));
    assert!(!reported("self.0.fmt(f, 1)", &[]));
    assert!(!reported("self.0.render(f)", &[]));
}

/// `Ok(())` after the writes adds nothing: the body is as trivial as its
/// writes, whichever idioms they are. `Ok` of anything else, or `Err(..)`,
/// is no filler and makes the body more than writes.
#[test]
fn an_ok_unit_after_the_writes_is_filler() {
    let writes = r#"write!(f, "{}", self.0)?;"#;
    assert!(reported(&format!("{writes} Ok(())"), &[]));
    assert!(!reported(&format!("{writes} Ok(())"), &["write_macro"]));
    assert!(reported(&format!("{writes} Ok(())"), &["write_str"]));
    assert!(!reported(&format!("{writes} Ok(1)"), &[]));
    assert!(!reported(&format!("{writes} Ok((), ())"), &[]));
    assert!(!reported(&format!("{writes} Err(fmt::Error)"), &[]));
}
