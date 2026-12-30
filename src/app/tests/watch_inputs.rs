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

/// A file is read again on every run, though its time is the same: a
/// report replaced by another of the same time (`mv` of a copy) is new
/// (#89 R12-01). Only what is no file is kept, a pipe read twice being
/// empty; `/dev/null` stands for one here.
#[test]
fn watch_mode_reads_a_file_again_whatever_its_time() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let path = dir.path().join("coverage.json");
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(path.display().to_string());
    let at = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let write = |text: &str| {
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(at).unwrap();
    };
    write("{}");
    config.read_coverage();
    write("{ }");
    let again = with_current_inputs(&config, dir.path()).unwrap();
    let text = again.coverage.as_ref().map(|c| c.text.clone());
    assert_eq!(text, Some(Ok("{ }".to_string())));

    config.test_quality.coverage_file = Some("/dev/null".to_string());
    config.read_coverage();
    let first = config.coverage.clone().unwrap();
    let kept =
        crate::adapters::source::coverage_file::CoverageFile::current("/dev/null", Some(&first));
    assert!(std::sync::Arc::ptr_eq(&first, &kept), "no file: kept");

    config.test_quality.coverage_file = Some(path.display().to_string());
    config.read_coverage();
    let file = config.coverage.clone().unwrap();
    let other =
        crate::adapters::source::coverage_file::CoverageFile::current("/dev/null", Some(&file));
    assert!(!std::sync::Arc::ptr_eq(&file, &other), "another path: read");
    std::fs::remove_file(&path).unwrap();
    let gone = with_current_inputs(&config, dir.path()).unwrap();
    let text = gone.coverage.as_ref().map(|c| c.text.is_err());
    assert_eq!(text, Some(true), "a deleted report is read, not kept");
}

/// A report that is no UTF-8 text is checked like any other: an LCOV file
/// in Latin-1 or UTF-16 is no JSON export and stops the run, instead of
/// passing as one that cannot be read (#89 R12-08).
#[test]
fn a_report_that_is_no_utf8_is_still_checked() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let path = dir.path().join("lcov.info");
    let mut config = Config::default();
    config.test_quality.coverage_file = Some(path.display().to_string());
    let latin1 = b"SF:src/caf\xe9.rs\nDA:1,1\nend_of_record\n".to_vec();
    let utf16 = [0xff, 0xfe, b'{', 0, b'}', 0].to_vec();
    for bytes in [latin1, utf16] {
        std::fs::write(&path, &bytes).unwrap();
        assert!(
            with_current_inputs(&config, dir.path()).is_none(),
            "{bytes:?}"
        );
    }
    let lossy = String::from_utf8_lossy(&[0xff, 0xfe, b'{', 0]).into_owned();
    let why = crate::adapters::analyzers::tq::llvm_json::check_text("r.json", &lossy);
    assert!(
        why.unwrap_err().contains("no UTF-8"),
        "the message says why"
    );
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
