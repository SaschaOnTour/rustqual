//! What the warning about a coverage report says.

use crate::app::pipeline::coverage_warning;

#[test]
fn a_report_that_cannot_be_read_says_why() {
    let broken = Err("a JSON export that does not parse: EOF".to_string());
    let warning = coverage_warning("coverage.json", &broken).unwrap();
    assert!(warning.contains("coverage.json"), "{warning}");
    assert!(warning.contains("EOF"), "{warning}");
    assert!(!warning.contains("says nothing"), "{warning}");
}

#[test]
fn a_report_about_other_files_says_so() {
    let warning = coverage_warning("coverage.json", &Ok(false)).unwrap();
    assert!(
        warning.contains("says nothing about the analysed files"),
        "{warning}"
    );
}

#[test]
fn a_measuring_report_is_not_warned_about() {
    assert_eq!(coverage_warning("coverage.json", &Ok(true)), None);
}
