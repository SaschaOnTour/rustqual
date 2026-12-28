//! A file at `[srp].nearly_full` of its length limit or more, but not over
//! it, is nearly full: a note that new code belongs in a file of its own, not
//! a finding.
use super::measured_values::run;
use crate::config::Config;

/// A file of `lines` production lines.
fn file_of(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("pub const C{i}: u8 = 0;\n"))
        .collect()
}

fn config() -> Config {
    let mut config = Config::default();
    config.srp.file_length = 10;
    config.srp.nearly_full = 0.9;
    config
}

#[test]
fn a_file_from_the_share_up_to_its_limit_is_nearly_full() {
    for (lines, nearly_full) in [(8, false), (9, true), (10, true), (11, false)] {
        let code = file_of(lines);
        let result = run(&config(), &[("src/lib.rs", &code)]);
        let file = &result.data.files[0];
        assert_eq!(file.production_lines, lines);
        assert_eq!(file.nearly_full, nearly_full, "{lines} of 10 lines");
    }
}

#[test]
fn nearly_full_is_no_finding() {
    let code = file_of(9);
    let full = run(&config(), &[("src/lib.rs", &code)]);
    let mut roomy = config();
    roomy.srp.nearly_full = 1.0;
    let roomy = run(&roomy, &[("src/lib.rs", &code)]);
    assert!(full.data.files[0].nearly_full);
    assert!(!roomy.data.files[0].nearly_full);
    let (full, roomy) = (&full.summary, &roomy.summary);
    assert_eq!(full.total_findings(), roomy.total_findings());
    assert_eq!(full.quality_score, roomy.quality_score);
}

#[test]
fn a_test_file_is_nearly_full_against_the_test_length() {
    let mut config = config();
    config.tests.file_length = Some(20);
    let code = format!("#[test]\nfn t() {{}}\n{}", file_of(17));
    let result = run(&config, &[("src/lib.rs", ""), ("tests/it.rs", &code)]);
    let file = result
        .data
        .files
        .iter()
        .find(|f| f.file == "tests/it.rs")
        .unwrap();
    assert_eq!(file.length_limit, 20);
    assert!(file.production_lines >= 18, "{file:?}");
    assert!(file.nearly_full, "{file:?}");
    // 9 lines would be nearly full against the production limit of 10.
    let code = format!("#[test]\nfn t() {{}}\n{}", file_of(7));
    let result = run(&config, &[("src/lib.rs", ""), ("tests/it.rs", &code)]);
    let file = result
        .data
        .files
        .iter()
        .find(|f| f.file == "tests/it.rs")
        .unwrap();
    assert!(file.production_lines >= 9, "{file:?}");
    assert!(!file.nearly_full, "{file:?}");
}
