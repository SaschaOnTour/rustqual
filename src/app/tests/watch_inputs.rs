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
/// (#89 R12-01).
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

    std::fs::remove_file(&path).unwrap();
    let gone = with_current_inputs(&config, dir.path()).unwrap();
    let text = gone.coverage.as_ref().map(|c| c.text.is_err());
    assert_eq!(text, Some(true), "a deleted report is read, not kept");

    // A file read before, a directory now: no stream was read, so it is
    // read again (#89 R13-03).
    std::fs::create_dir(&path).unwrap();
    let directory = with_current_inputs(&config, dir.path()).unwrap();
    let text = directory.coverage.as_ref().map(|c| c.text.is_err());
    assert_eq!(text, Some(true), "a directory is read, not kept");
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
    // A JSON export whose path is no UTF-8: repaired, it could name another
    // file (#89 R13-02).
    let export = b"{\"data\":[{\"files\":[{\"filename\":\"src/caf\xe9.rs\"}]}]}".to_vec();
    std::fs::write(&path, export).unwrap();
    assert!(with_current_inputs(&config, dir.path()).is_none(), "JSON");
    let read =
        crate::adapters::source::coverage_file::CoverageFile::read(&path.display().to_string());
    assert!(read.no_utf8, "{read:?}");
    let mut config_read = config.clone();
    config_read.coverage = Some(std::sync::Arc::new(read));
    let why = crate::app::setup::check_coverage(&config_read).unwrap_err();
    assert!(why.contains("no UTF-8 text"), "{why}");
    // UTF-16 without a byte order mark: ASCII is valid UTF-8 with NUL bytes,
    // which JSON text never holds.
    let utf16: Vec<u8> = "{\"data\":[]}".bytes().flat_map(|b| [b, 0]).collect();
    std::fs::write(&path, utf16).unwrap();
    assert!(
        with_current_inputs(&config, dir.path()).is_none(),
        "UTF-16LE"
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

/// Watch mode reads the report again on every run, which a pipe or a
/// device cannot give: it opens none (a pipe would block the run until
/// something writes to it, and hand over its text once), and the run goes
/// on without a measurement, with a warning, as for a missing report; a
/// stream read before is not kept, whatever stands at the path now (#89
/// R14-01/02). A single run reads one as any file.
#[cfg(unix)]
#[test]
fn watch_mode_reads_the_report_from_a_file_only() {
    use crate::adapters::source::coverage_file::CoverageFile;
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let fifo = dir.path().join("fifo.json");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    assert!(made.is_ok_and(|status| status.success()), "mkfifo");
    let device = dir.path().join("device.json");
    std::os::unix::fs::symlink("/dev/null", &device).unwrap();
    let mut config = Config::default();
    for path in [&fifo, &device] {
        config.test_quality.coverage_file = Some(path.display().to_string());
        let current = with_current_inputs(&config, dir.path()).expect("runs");
        let why = current
            .coverage
            .as_ref()
            .map(|c| c.text.clone().unwrap_err());
        assert!(
            why.is_some_and(|why| why.contains("watch mode")),
            "{path:?}"
        );
    }
    let once = CoverageFile::read(&device.display().to_string());
    assert_eq!(once.text, Ok(String::new()), "a single run reads it");

    // What was read from a stream before is read anew: a file now.
    let path = dir.path().join("coverage.json");
    std::os::unix::fs::symlink("/dev/null", &path).unwrap();
    config.test_quality.coverage_file = Some(path.display().to_string());
    config.read_coverage();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, "{\"data\": []}").unwrap();
    let current = with_current_inputs(&config, dir.path()).unwrap();
    let text = current.coverage.as_ref().map(|c| c.text.clone());
    assert_eq!(text, Some(Ok("{\"data\": []}".to_string())));
}

/// At the start too, watch mode opens no pipe or device: the first read of
/// a `--watch` run would block on a pipe until something writes to it
/// (#89 R14-01). A single run reads it, and an empty one is no export.
#[cfg(unix)]
#[test]
fn watch_mode_starts_without_opening_a_stream() {
    use clap::Parser;
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let device = dir.path().join("device.json");
    std::os::unix::fs::symlink("/dev/null", &device).unwrap();
    let (root, report) = (
        dir.path().display().to_string(),
        device.display().to_string(),
    );
    let args = |watch: bool| {
        let mut args = vec!["rustqual", &root, "--coverage", &report];
        args.extend(watch.then_some("--watch"));
        crate::cli::Cli::parse_from(args)
    };
    let watched = crate::app::setup::setup_config(&args(true)).expect("starts");
    let why = watched
        .coverage
        .as_ref()
        .map(|c| c.text.clone().unwrap_err());
    assert!(why.is_some_and(|why| why.contains("watch mode")));
    assert_eq!(crate::app::setup::setup_config(&args(false)).err(), Some(2));
}
