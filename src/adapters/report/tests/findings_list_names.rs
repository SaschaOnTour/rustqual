//! Which function a findings-list entry names: its finding's own where the
//! finding knows it, else the one at its line, the same in every order.
use crate::domain::findings::{
    ComplexityFinding, ComplexityFindingKind, DryFinding, DryFindingDetails, DryFindingKind,
    SrpFinding, SrpFindingDetails, SrpFindingKind,
};
use crate::domain::{AnalysisData, AnalysisFindings, Dimension, Finding, Severity};
use crate::report::findings_list::{collect_all_findings, FindingEntry};
use crate::report::{AnalysisResult, Summary};

fn common(_dim: Dimension) -> Finding {
    Finding {
        file: "lib.rs".into(),
        line: 3,
        column: 0,
        rule_id: "r".into(),
        message: "m".into(),
        severity: Severity::Medium,
        suppressed: false,
    }
}

fn frec(
    file: &str,
    line: usize,
    qualified_name: &str,
) -> crate::domain::analysis_data::FunctionRecord {
    super::fixtures::function_record(
        file,
        line,
        qualified_name,
        crate::domain::analysis_data::FunctionClassification::Operation,
    )
}

fn line_entry_with_functions(
    functions: Vec<crate::domain::analysis_data::FunctionRecord>,
) -> FindingEntry {
    // A struct finding names no function: it is looked up at its line.
    let f = SrpFinding {
        common: common(Dimension::Srp),
        kind: SrpFindingKind::StructCohesion,
        details: SrpFindingDetails::StructCohesion {
            struct_name: "S".into(),
            lcom4: 1,
            field_count: 0,
            method_count: 0,
            fan_out: 0,
            composite_score: 0.0,
            clusters: vec![],
        },
    };
    entry_of(f, functions)
}

/// The entry of the SRP finding `f` among `functions`.
fn entry_of(
    f: SrpFinding,
    functions: Vec<crate::domain::analysis_data::FunctionRecord>,
) -> FindingEntry {
    collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            srp: vec![f],
            ..Default::default()
        },
        data: AnalysisData {
            functions,
            ..Default::default()
        },
    })
    .into_iter()
    .next()
    .expect("one entry")
}

/// A complexity finding names its own function, whatever stands at its line.
#[test]
fn a_complexity_finding_names_its_own_function() {
    let f = ComplexityFinding {
        function: "own_fn".into(),
        common: common(Dimension::Complexity),
        kind: ComplexityFindingKind::Cognitive,
        metric_value: 10,
        threshold: 0,
    };
    let entry = collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            complexity: vec![f],
            ..Default::default()
        },
        data: AnalysisData {
            functions: vec![frec("lib.rs", 3, "other_fn")],
            ..Default::default()
        },
    });
    assert_eq!(entry[0].function_name, "own_fn");
}

/// Two functions on the line: the same one in every order.
#[test]
fn the_lookup_takes_the_same_function_in_every_order() {
    let ab = line_entry_with_functions(vec![frec("lib.rs", 3, "a"), frec("lib.rs", 3, "b")]);
    let ba = line_entry_with_functions(vec![frec("lib.rs", 3, "b"), frec("lib.rs", 3, "a")]);
    assert_eq!(ab.function_name, ba.function_name);
}

#[test]
fn function_name_at_requires_exact_file_and_line_match() {
    // The finding sits at lib.rs:3. An exact-match record supplies its name;
    // records that differ in file OR line must not match (pins the
    // `fr.file == file && fr.line == line` lookup against `&&`→`||` / `==`→`!=`).
    let exact = line_entry_with_functions(vec![frec("lib.rs", 3, "right_fn")]);
    assert_eq!(exact.function_name, "right_fn", "exact match supplies name");

    let mismatched = line_entry_with_functions(vec![
        frec("lib.rs", 99, "wrong_line"),
        frec("other.rs", 3, "wrong_file"),
    ]);
    assert_eq!(
        mismatched.function_name, "",
        "no record matches both file and line → empty name"
    );
}

/// A structural finding names its item: of two methods on the line, the
/// one it is about; none if the item is no function there.
#[test]
fn a_structural_finding_names_its_item() {
    let structural = |item: &str| SrpFinding {
        common: common(Dimension::Srp),
        kind: SrpFindingKind::Structural,
        details: SrpFindingDetails::Structural {
            item_name: item.into(),
            code: "SLM".into(),
            detail: String::new(),
        },
    };
    let method = |name: &str| {
        let mut f = frec("lib.rs", 3, &format!("A::{name}"));
        f.name = name.into();
        f
    };
    let methods = || vec![method("a"), method("z")];
    assert_eq!(entry_of(structural("z"), methods()).function_name, "A::z");
    assert_eq!(entry_of(structural("a"), methods()).function_name, "A::a");
    assert_eq!(entry_of(structural("Type"), methods()).function_name, "");
    // Two methods of that name at the line: the finding does not say which.
    let in_b = |name: &str| {
        let mut f = frec("lib.rs", 3, &format!("B::{name}"));
        f.name = name.into();
        f
    };
    let twins = vec![method("h"), in_b("h")];
    assert_eq!(entry_of(structural("h"), twins).function_name, "");
}

/// The name a dead-code finding for `named` shows among `methods`
/// (`(parent, name)` pairs, all at lib.rs:3).
fn dead_code_owner(named: &str, methods: &[(Option<&str>, &str)]) -> String {
    let functions = methods
        .iter()
        .map(|(parent, name)| {
            let qualified = parent.map_or(name.to_string(), |p| format!("{p}::{name}"));
            let mut f = frec("lib.rs", 3, &qualified);
            f.name = name.to_string();
            f.parent_type = parent.map(str::to_string);
            f
        })
        .collect();
    let f = DryFinding {
        common: common(Dimension::Dry),
        kind: DryFindingKind::DeadCodeUncalled,
        details: DryFindingDetails::DeadCode {
            qualified_name: named.into(),
            suggestion: None,
            hint: "",
        },
    };
    collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            dry: vec![f],
            ..Default::default()
        },
        data: AnalysisData {
            functions,
            ..Default::default()
        },
    })
    .into_iter()
    .next()
    .expect("one entry")
    .function_name
}

/// A finding the dead-code check names is shown as the analysis names the
/// function (`Foo<T>::alpha` for its `Foo::alpha`), and among two of one
/// name on the line it is the one it names; a bare name (a trait's default
/// method) only where it is the only one of that name there.
#[test]
fn a_named_finding_is_shown_as_the_analysis_names_its_function() {
    let generic = [(Some("Foo<T>"), "alpha"), (Some("Bar"), "alpha")];
    assert_eq!(dead_code_owner("Foo::alpha", &generic), "Foo<T>::alpha");
    assert_eq!(dead_code_owner("Bar::alpha", &generic), "Bar::alpha");
    let two = [(Some("A"), "h"), (Some("B"), "h")];
    assert_eq!(dead_code_owner("B::h", &two), "B::h");
    assert_eq!(dead_code_owner("A::h", &two), "A::h");
    assert_eq!(dead_code_owner("f", &[(Some("T"), "f")]), "T::f");
    assert_eq!(
        dead_code_owner("f", &[(Some("T"), "f"), (Some("S"), "f")]),
        "f"
    );
    assert_eq!(dead_code_owner("gone", &[(None, "other")]), "gone");
    // Two impls of one type that read alike without their arguments.
    let tied = [(Some("Foo<'a, T>"), "z"), (Some("Foo<'a, u8>"), "z")];
    assert_eq!(dead_code_owner("Foo::z", &tied), "Foo::z");
    // One method twice on its line, under two `cfg`s, is still one.
    let twins = [(Some("Foo<T>"), "z"), (Some("Foo<T>"), "z")];
    assert_eq!(dead_code_owner("Foo::z", &twins), "Foo<T>::z");
}

/// A dead type, constant or field is no function's: it names none, also
/// where a function stands at its line.
#[test]
fn a_dead_declaration_names_no_function() {
    let f = DryFinding {
        common: common(Dimension::Dry),
        kind: DryFindingKind::DeadTypeUnused,
        details: DryFindingDetails::DeadType {
            name: "B".into(),
            item: "struct",
            suggestion: String::new(),
            hint: "",
        },
    };
    let entries = collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            dry: vec![f],
            ..Default::default()
        },
        data: AnalysisData {
            functions: vec![frec("lib.rs", 3, "A::h")],
            ..Default::default()
        },
    });
    assert_eq!(entries[0].function_name, "");
}
