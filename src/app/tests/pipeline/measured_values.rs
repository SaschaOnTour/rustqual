//! Every function and every file carries what it measures and the limit it is
//! measured against, below the limit too, and a finding exists exactly where
//! a value is over its limit.
use super::analysed_files;
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::analysis_data::{FileRecord, FunctionLimits, FunctionRecord};
use crate::domain::findings::{ComplexityFindingKind, SrpFindingDetails, SrpFindingKind};
use crate::report::AnalysisResult;

const LIB: &str = "\
pub fn short(a: u8) -> u8 { a }

pub struct S;
impl Clone for S {
    fn clone(&self) -> Self { S }
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks() { assert_eq!(super::short(1), 1); }
}
";

fn function<'a>(result: &'a AnalysisResult, name: &str) -> &'a FunctionRecord {
    let found = result.data.functions.iter().find(|f| f.name == name);
    found.unwrap_or_else(|| panic!("no function {name}"))
}

fn file<'a>(result: &'a AnalysisResult, path: &str) -> &'a FileRecord {
    let found = result.data.files.iter().find(|f| f.file == path);
    found.unwrap_or_else(|| panic!("no file {path}: {:?}", result.data.files))
}

pub(super) fn run(config: &Config, files: &[(&str, &str)]) -> AnalysisResult {
    let parse = |(path, code): &(&str, &str)| {
        let syntax = syn::parse_file(code).unwrap();
        (path.to_string(), code.to_string(), syntax)
    };
    run_analysis(files.iter().map(parse).collect(), config)
}

#[test]
fn a_function_below_every_limit_carries_its_limits() {
    let result = analysed_files(&[("src/lib.rs", LIB)]);
    let defaults = Config::default();
    let cx = &defaults.complexity;
    assert_eq!(
        function(&result, "short").limits,
        FunctionLimits {
            function_lines: Some(cx.max_function_lines),
            cognitive: Some(cx.max_cognitive),
            cyclomatic: Some(cx.max_cyclomatic),
            nesting: Some(cx.max_nesting_depth),
            parameters: Some(defaults.srp.max_parameters),
        }
    );
}

#[test]
fn a_test_function_is_measured_against_the_test_length() {
    let mut config = Config::default();
    config.tests.max_function_lines = Some(7);
    let result = run(&config, &[("src/lib.rs", LIB)]);
    assert_eq!(function(&result, "checks").limits.function_lines, Some(7));
    assert_eq!(
        function(&result, "short").limits.function_lines,
        Some(config.complexity.max_function_lines)
    );
}

#[test]
fn a_trait_impl_has_no_parameter_limit() {
    let result = analysed_files(&[("src/lib.rs", LIB)]);
    let limits = function(&result, "clone").limits;
    assert_eq!(limits.parameters, None, "its signature is the trait's");
    assert!(limits.cognitive.is_some());
}

#[test]
fn a_check_switched_off_gives_no_limit() {
    let mut config = Config::default();
    config.complexity.enabled = false;
    config.srp.enabled = false;
    let result = run(&config, &[("src/lib.rs", LIB)]);
    assert_eq!(function(&result, "short").limits, FunctionLimits::default());
    assert!(result.data.files.is_empty(), "no file length without SRP");
}

#[test]
fn complexity_switched_off_leaves_the_parameter_limit() {
    let mut config = tight();
    config.complexity.enabled = false;
    let result = run(&config, &[("src/lib.rs", CODE)]);
    let two = function(&result, "two");
    assert_eq!(two.limits.parameters, Some(1));
    assert_eq!(two.limits.cognitive, None);
    let params = result.findings.srp.iter();
    assert!(params
        .filter(|s| s.kind == SrpFindingKind::ParameterCount)
        .any(|s| s.common.line == two.line));
}

#[test]
fn srp_switched_off_leaves_the_complexity_limits() {
    let mut config = tight();
    config.srp.enabled = false;
    let result = run(&config, &[("src/lib.rs", CODE)]);
    let limits = function(&result, "two").limits;
    assert_eq!(limits.parameters, None);
    assert_eq!(limits.cognitive, Some(1));
    assert!(result.data.files.is_empty());
}

#[test]
fn every_file_carries_its_lines_and_limit() {
    let mut config = Config::default();
    config.tests.file_length = Some(9);
    let it = "#[test]\nfn it() {\n    assert!(true);\n}\n";
    let result = run(&config, &[("src/lib.rs", LIB), ("tests/it.rs", it)]);
    let lib = file(&result, "src/lib.rs");
    assert_eq!(lib.length_limit, config.srp.file_length);
    assert_eq!(
        lib.production_lines, 5,
        "blank lines and the test module do not count"
    );
    let it = file(&result, "tests/it.rs");
    assert_eq!(it.length_limit, 9);
    assert_eq!(it.production_lines, 4);
}

/// Limits low enough that `CODE` is over some of them and under others.
pub(super) fn tight() -> Config {
    let mut config = Config::default();
    config.complexity.max_cognitive = 1;
    config.complexity.max_cyclomatic = 2;
    config.complexity.max_nesting_depth = 1;
    config.complexity.max_function_lines = 3;
    config.tests.max_function_lines = Some(1);
    config.srp.max_parameters = 1;
    config.srp.file_length = 10;
    config
}

pub(super) const CODE: &str = "\
pub fn one(a: u8) -> u8 { a }
pub fn two(a: u8, b: u8) -> u8 {
    if a > b {
        if b > 1 { a } else { b }
    } else {
        b
    }
}
pub fn three(a: bool) -> u8 {
    if a { 1 } else { 2 }
}
#[cfg(test)]
mod tests {
    #[test]
    fn t() {
        assert_eq!(super::one(1), 1);
    }
}
";

/// The values and limits the data shows, and the findings the run reports,
/// cannot disagree: a finding exists exactly where a value is over its limit.
#[test]
fn a_function_finding_exists_exactly_where_a_value_is_over_its_limit() {
    let result = run(&tight(), &[("src/lib.rs", CODE)]);
    let finding = |kind: ComplexityFindingKind, f: &FunctionRecord| {
        let mut found = result.findings.complexity.iter();
        found
            .find(|c| c.kind == kind && c.common.line == f.line)
            .map(|c| (c.metric_value, c.threshold))
    };
    let over = FunctionLimits::over;
    for f in &result.data.functions {
        let (m, l) = (f.complexity.as_ref().unwrap(), &f.limits);
        let pairs = [
            (
                ComplexityFindingKind::Cognitive,
                m.cognitive_complexity,
                l.cognitive,
            ),
            (
                ComplexityFindingKind::Cyclomatic,
                m.cyclomatic_complexity,
                l.cyclomatic,
            ),
            (
                ComplexityFindingKind::NestingDepth,
                m.max_nesting,
                l.nesting,
            ),
            (
                ComplexityFindingKind::FunctionLength,
                m.function_lines,
                l.function_lines,
            ),
        ];
        for (kind, value, limit) in pairs {
            let expected = over(limit, value).then(|| (value, limit.unwrap()));
            assert_eq!(finding(kind, f), expected, "{kind:?} of {}", f.name);
        }
        let params = result
            .findings
            .srp
            .iter()
            .any(|s| s.kind == SrpFindingKind::ParameterCount && s.common.line == f.line);
        assert_eq!(
            params,
            over(l.parameters, f.parameter_count),
            "parameters of {}",
            f.name
        );
    }
    let lengths = result.findings.complexity.iter();
    assert!(
        lengths
            .filter(|c| c.kind == ComplexityFindingKind::FunctionLength)
            .count()
            >= 2
    );
}

#[test]
fn a_file_finding_exists_exactly_where_its_length_is_over_its_limit() {
    let files = [("src/lib.rs", CODE), ("src/small.rs", "pub fn s() {}\n")];
    let result = run(&tight(), &files);
    for file in &result.data.files {
        // A module finding is also given for too many clusters; only its length counts here.
        let long = result.findings.srp.iter().any(|s| match &s.details {
            SrpFindingDetails::ModuleLength {
                production_lines,
                length_limit,
                ..
            } => {
                s.common.file == file.file
                    && (*production_lines, *length_limit)
                        == (file.production_lines, file.length_limit)
                    && production_lines > length_limit
            }
            _ => false,
        });
        assert_eq!(
            long,
            file.production_lines > file.length_limit,
            "{}",
            file.file
        );
    }
    assert_eq!(result.data.files.len(), 2);
    assert!(result
        .findings
        .srp
        .iter()
        .any(|s| s.kind == SrpFindingKind::ModuleLength));
}
