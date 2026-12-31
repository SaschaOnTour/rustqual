//! BP-006 tells a dispatch (a call per arm with what the arm has) from a
//! value mapping (a value per arm, a constructor, a value made of constants).

use super::*;

#[test]
fn test_bp006_dispatch_to_functions_not_flagged() {
    let arms = |call: &str| {
        let named = |v: &str| call.replace("{v}", &v.to_lowercase()).replace("{V}", v);
        let arm = |v: &str| format!("Format::{v} => {}(report),", named(v));
        let arms: String = ["Json", "Text", "Sarif", "Html"]
            .iter()
            .map(|v| arm(v))
            .collect();
        format!("enum Format {{ Json, Text, Sarif, Html }}\nfn show(f: Format, report: u8) {{ match f {{ {arms} }} }}")
    };
    let flagged = |code: &str| {
        let findings = detect_boilerplate(&parse(code), &BoilerplateConfig::default());
        findings.iter().any(|f| f.pattern_id == "BP-006")
    };
    assert!(!flagged(&arms("print_{v}")), "a call per arm is dispatch");
    let in_macro = arms("print_{v}").replace("(report)", "(vec![report])");
    assert!(
        !flagged(&in_macro),
        "what the arm has inside a macro too (R4-20)"
    );
    for held in [
        "(format!(\"{report}\"))",
        "(serde_json::json!({\"k\": report}))",
    ] {
        let in_macro = arms("print_{v}").replace("(report)", held);
        assert!(
            !flagged(&in_macro),
            "a placeholder or unread syntax: {held}"
        );
    }
    let constant = arms("print_{v}").replace("(report)", "(vec![1])");
    assert!(flagged(&constant), "a macro of constants is a constant");
    assert!(!flagged(&arms("report::print_{v}")), "through a module too");
    let no_arguments = arms("print_{v}").replace("(report)", "()");
    assert!(!flagged(&no_arguments), "a call without arguments too");
    assert!(flagged(&arms("Shown::{V}")), "a variant built per arm maps");
}

/// A value made of constants per arm maps, a call with what the arm has
/// dispatches, whoever is in front of the function.
#[test]
fn test_bp006_values_of_constants_map() {
    let flagged = |code: &str| {
        let findings = detect_boilerplate(&parse(code), &BoilerplateConfig::default());
        findings.iter().any(|f| f.pattern_id == "BP-006")
    };
    let constant = |value: &str| {
        let arm = |v: &str| {
            format!(
                "Format::{v} => {},",
                value.replace("{v}", &v.to_lowercase())
            )
        };
        let arms: String = ["Json", "Text", "Sarif", "Html"]
            .iter()
            .map(|v| arm(v))
            .collect();
        format!("enum Format {{ Json, Text, Sarif, Html }}\nfn show(f: Format) -> V {{ match f {{ {arms} }} }}")
    };
    assert!(
        flagged(&constant("HeaderValue::from_static(\"{v}\")")),
        "a value made of constants per arm maps"
    );
    assert!(
        flagged(&constant("State::root(include_bytes!(\"{v}\"))")),
        "a constant a macro makes too"
    );
    for value in [
        "Box::new(Unit{v})",
        "u32::from(LIMIT_{v})",
        "i64::from(-1i8)",
        "Level::{v}()",
        "Self::from(Kind::A{v})",
        "make(\"{v}\", -1)",
        "Box::new(Some(\"{v}\"))",
        "Box::new(Kind::Wrap(Unit{v}))",
    ] {
        assert!(flagged(&constant(value)), "{value}: a value per arm maps");
    }
    for call in [
        "scores::{v}(text, list)",
        "print_{v}(text)",
        "run_{v}()",
        "Self::print_{v}(report)",
        "Printer::print_{v}(report)",
        "run(Self::h_{v})",
        "make(Level::fast_{v})",
        "Box::new(Some(report_{v}))",
    ] {
        assert!(
            !flagged(&constant(call)),
            "{call}: a call per arm dispatches"
        );
    }
}
