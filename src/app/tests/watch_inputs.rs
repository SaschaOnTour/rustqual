//! What watch mode reads again before each run.

use crate::app::setup::with_current_inputs;
use crate::config::Config;

/// Watch mode reads the coverage report again on every run, and checks it as
/// at the start: an LCOV file written meanwhile skips the run instead of
/// a run without its measurement; a valid one is read as it is now.
#[test]
fn watch_mode_reads_and_checks_the_coverage_report_on_every_run() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let path = dir.path().join("coverage.json");
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(path.display().to_string());
    std::fs::write(&path, "{\"data\": []}").unwrap();
    let current = with_current_inputs(&config, dir.path()).expect("a JSON export");
    let text = current.coverage.as_ref().map(|c| c.text.clone());
    assert_eq!(text, Some(Ok("{\"data\": []}".to_string())));
    std::fs::write(&path, "SF:src/lib.rs\nDA:1,1\nend_of_record\n").unwrap();
    assert!(with_current_inputs(&config, dir.path()).is_none());
    std::fs::remove_file(&path).unwrap();
    assert!(
        with_current_inputs(&config, dir.path()).is_some(),
        "missing"
    );
}

/// A report watch mode has read is read again only once it is written
/// again: a pipe, read twice, would be empty the second time.
#[test]
fn watch_mode_keeps_a_report_that_was_not_written_since() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let path = dir.path().join("coverage.json");
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(path.display().to_string());
    std::fs::write(&path, "{}").unwrap();
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(earlier).unwrap();
    config.read_coverage();
    let first = config.coverage.clone().unwrap();
    let again = with_current_inputs(&config, dir.path()).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &first,
        again.coverage.as_ref().unwrap()
    ));
    std::fs::write(&path, "{ }").unwrap();
    let written = with_current_inputs(&config, dir.path()).unwrap();
    let text = written.coverage.as_ref().map(|c| c.text.clone());
    assert_eq!(text, Some(Ok("{ }".to_string())));
}

/// A report read from another path is not taken for this one, though its
/// time is the same: the configuration names the report now asked for.
#[test]
fn a_report_of_another_path_is_read_anew() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let (first, second) = (dir.path().join("a.json"), dir.path().join("b.json"));
    std::fs::write(&first, "{\"a\": 1}").unwrap();
    std::fs::write(&second, "{\"b\": 2}").unwrap();
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for path in [&first, &second] {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(at).unwrap();
    }
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(first.display().to_string());
    config.read_coverage();
    config.test_quality.coverage_file = Some(second.display().to_string());
    config.read_coverage();
    let text = config.coverage.as_ref().map(|c| c.text.clone());
    assert_eq!(text, Some(Ok("{\"b\": 2}".to_string())));
}
