use super::*;

// ── Trait-Blanket-Dispatch reachability ─────────────────────────────
//
// Reproduces the v1.2.2 setup that triggered the original concern: a
// helper function only reachable via `<T as Reporter>::render → <T as
// ReporterImpl>::publish → helper`. The fear was that the analyzer
// can't trace the blanket-impl indirection and would mark `helper` as
// Uncalled or TestOnly. The visitor in `call_targets.rs` records
// method-name calls (`self.publish()` → "publish") and free-function
// calls (`helper()` → "helper") regardless of where they appear, so
// both sides of the chain are captured by name and the helper stays
// production-reachable.

/// Three-file workspace mirroring the v1.2.2 incident: `ports/reporter.rs`
/// (trait defs + blanket `impl<T: ReporterImpl> Reporter for T`),
/// `sarif/rules.rs` (the helper that was flagged), and `sarif/mod.rs` (the
/// concrete `SarifReporter` + a `#[cfg(test)]` module calling the helper via a
/// pub-API wrapper — the thing that made it look test-only).
fn blanket_dispatch_parsed() -> Vec<(String, String, syn::File)> {
    let pf = |path: &str, src: &str| {
        (
            path.to_string(),
            String::new(),
            syn::parse_file(src).expect("parse fixture"),
        )
    };
    vec![
        pf(
            "src/ports/reporter.rs",
            r#"
            pub trait ReporterImpl {
                type Output;
                fn publish(&self) -> Self::Output;
            }
            pub trait Reporter {
                type Output;
                fn render(&self) -> Self::Output;
            }
            impl<T: ReporterImpl> Reporter for T {
                type Output = T::Output;
                fn render(&self) -> Self::Output { self.publish() }
            }
            "#,
        ),
        pf(
            "src/adapters/report/sarif/rules.rs",
            r#"
            pub(super) fn sarif_rules() -> Vec<String> {
                vec![String::from("rule")]
            }
            "#,
        ),
        pf(
            "src/adapters/report/sarif/mod.rs",
            r#"
            use super::rules::sarif_rules;
            pub struct SarifReporter;
            impl ReporterImpl for SarifReporter {
                type Output = String;
                fn publish(&self) -> Self::Output {
                    let _r = sarif_rules();
                    String::new()
                }
            }
            pub fn build_sarif_string() -> String {
                let r = SarifReporter;
                r.render()
            }
            #[cfg(test)]
            mod tests {
                use super::build_sarif_string;
                #[test]
                fn it() { let _ = build_sarif_string(); }
            }
            "#,
        ),
    ]
}

// Production path `<SarifReporter as Reporter>::render → …ReporterImpl::publish
// → sarif_rules()` reaches the helper through a trait-blanket impl. If the
// analyzer can't trace that, it sees only the `#[cfg(test)]` caller and wrongly
// concludes `sarif_rules` is TestOnly. It must NOT be flagged dead-code.
#[test]
fn helper_reached_via_trait_blanket_dispatch_is_not_dead_code() {
    let parsed = blanket_dispatch_parsed();
    let warnings = dead_code_in(
        &parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
    );
    assert!(
        !warnings.iter().any(|w| w.function_name() == "sarif_rules"),
        "sarif_rules is reached via trait-blanket dispatch and must not be flagged dead-code, got: {:?}",
        warnings.iter().map(|w| (w.function_name(), &w.kind)).collect::<Vec<_>>()
    );
}

#[test]
fn fn_called_only_in_repeat_macro_arg_not_dead_code() {
    // `caller` invokes `helper()` ONLY inside a `vec![_; n]` *repeat* macro.
    // Before the macro-token fix, `visit_macro` (call_targets.rs) re-parsed the
    // body only as a comma-separated expr list; the `;` separator failed that
    // parse and EVERY call edge in the macro was dropped, so `helper` was
    // wrongly reported dead. `recover_exprs`' block fallback now recovers it.
    //
    // The comma-expr form `vec![helper()]` was already handled; the fix covers
    // the forms that don't parse as an expr list — repeat (`;`) and block
    // bodies. See the bound-local control below for the non-macro baseline.
    let code = r#"
        fn helper() -> i32 { 42 }
        fn caller() -> Vec<i32> { vec![helper(); 3] }
        #[cfg(test)]
        mod tests {
            #[test]
            fn t() { let _ = super::caller(); }
        }
    "#;
    let parsed = parse(code);
    let warnings = dead_code_warnings(&parsed);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "helper"),
        "helper() called inside a vec![_; n] repeat macro must not be flagged dead, got {warnings:?}"
    );
}

#[test]
fn component_referenced_only_in_dsl_macro_not_dead_code() {
    // Dioxus-style: `LiveLogViewer` is a production component referenced only
    // inside an `rsx!` DSL body whose nested elements + attributes parse as
    // none of expr-list / block / expr. `recover_exprs` yields nothing, so the
    // raw `idents_in_tokens` fallback must still register the reference —
    // otherwise the component is wrongly flagged dead (a real-world rsx! symptom).
    let code = r#"
        fn LiveLogViewer() { let _ = 1; }
        fn app() { rsx! { div { class: "log", LiveLogViewer {} } }; }
        fn main() { app(); }
    "#;
    let parsed = parse(code);
    let warnings = dead_code_warnings(&parsed);
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "LiveLogViewer"),
        "component referenced only inside an rsx! DSL macro must not be dead, got {warnings:?}"
    );
}

#[test]
fn fn_named_like_a_lowercase_dsl_tag_is_still_dead_code() {
    // `view` is an unused production fn whose name also appears as a lowercase
    // DSL element tag (`view { .. }`) in a rendered body. A lowercase tag is not
    // a component/struct, so the positional harvest must NOT record it — `view`
    // stays flagged dead. Guards the UpperCamelCase brace-group gate.
    let code = r#"
        fn view() { let _ = 1; }
        fn app() { rsx! { view { class: "x", Widget {} } }; }
        fn main() { app(); }
    "#;
    let parsed = parse(code);
    let warnings = dead_code_warnings(&parsed);
    assert!(
        warnings.iter().any(|w| w.function_name() == "view"),
        "a fn matching only a lowercase DSL tag must still be flagged dead, got {warnings:?}"
    );
}

#[test]
fn fn_named_like_a_dsl_prop_key_is_still_dead_code() {
    // Negative control for the positional raw harvest: `render_label` appears in
    // the rsx! body ONLY as a prop key (`Widget { render_label: "x" }`), not in
    // call/construction position. It must NOT be harvested as a call, so the
    // genuinely-uncalled `render_label` stays flagged dead — guarding against
    // the over-collection false-negative the raw-ident fallback would have had.
    let code = r#"
        fn render_label() { let _ = 1; }
        fn app() { rsx! { Widget { render_label: "x" } }; }
        fn main() { app(); }
    "#;
    let parsed = parse(code);
    let warnings = dead_code_warnings(&parsed);
    assert!(
        warnings.iter().any(|w| w.function_name() == "render_label"),
        "a fn matching only a DSL prop key must still be flagged dead, got {warnings:?}"
    );
}

#[test]
fn fn_called_via_bound_local_not_dead_code_control() {
    // Control for `fn_called_only_in_repeat_macro_arg_not_dead_code`: the same
    // call routed through a bound local (`let h = helper(); vec![h]`) is a
    // plain AST call expression — not buried in macro tokens — so the edge is
    // recorded and `helper` is correctly NOT dead. Isolates the bug to macro
    // token streams, not to `vec!` itself.
    let code = r#"
        fn helper() -> i32 { 42 }
        fn caller() -> Vec<i32> { let h = helper(); vec![h] }
        #[cfg(test)]
        mod tests {
            #[test]
            fn t() { let _ = super::caller(); }
        }
    "#;
    let parsed = parse(code);
    let warnings = dead_code_warnings(&parsed);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "helper"),
        "helper() via a bound local must not be flagged dead, got {warnings:?}"
    );
}

#[test]
fn test_only_called_fn_is_not_uncalled() {
    // A production fn called only from tests is TestOnly, NOT Uncalled — guards
    // the `!test_calls.contains(qualified)` term of `find_uncalled` (a `||`
    // there would wrongly report it as uncalled).
    let parsed =
        parse("fn helper() { let _ = 1; } #[cfg(test)] mod tests { #[test] fn t() { helper(); } }");
    let warnings = dead_code_warnings(&parsed);
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "helper" && matches!(w.kind, DeadCodeKind::Uncalled)),
        "a test-only fn must not be reported as Uncalled, got {warnings:?}"
    );
}
