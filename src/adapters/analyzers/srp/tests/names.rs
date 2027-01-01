//! Which module names say nothing about their content (SRP-004).

use crate::adapters::analyzers::srp::names::topicless_module;
use crate::config::sections::SrpConfig;

/// The package roots of the tables: the analysis root and `crates/x`.
fn roots() -> crate::adapters::shared::crate_roots::CrateRoots {
    let anchors = ["src/lib.rs", "crates/x/src/lib.rs"].into_iter();
    let paths = CASES.iter().map(|(path, _)| *path).chain(anchors);
    crate::adapters::shared::crate_roots::CrateRoots::of(paths, None)
}

/// (path, the name reported, or `None`)
const CASES: &[(&str, Option<&str>)] = &[
    // A word of `topicless_names`, alone or numbered.
    ("src/utils.rs", Some("utils")),
    ("src/misc.rs", Some("misc")),
    ("src/helpers/mod.rs", Some("helpers")),
    ("src/common.rs", Some("common")),
    ("src/utils2.rs", Some("utils2")),
    ("src/misc_b.rs", Some("misc_b")),
    // A word of `split_names` only with a number or a letter.
    ("src/part2.rs", Some("part2")),
    ("src/phase_1.rs", Some("phase_1")),
    ("src/tests/part_a.rs", Some("part_a")),
    ("src/part.rs", None),
    ("src/phase.rs", None),
    // A number alone.
    ("src/2.rs", Some("2")),
    ("src/v2/mod.rs", None),
    // `_tests` is cut off before the name is judged.
    ("src/utils_tests.rs", Some("utils_tests")),
    ("src/parser_tests.rs", None),
    // Names with a topic.
    ("src/parser.rs", None),
    ("src/base64.rs", None),
    ("src/sha256.rs", None),
    ("src/http2.rs", None),
    ("src/check_a.rs", None),
    ("src/utility_belt.rs", None),
    ("src/commons_math.rs", None),
    // Crate roots and the test helpers the Rust book names `tests/common`.
    ("src/lib.rs", None),
    ("src/main.rs", None),
    ("build.rs", None),
    ("src/bin/tool/main.rs", None),
    ("tests/common/mod.rs", None),
    ("crates/x/tests/common/mod.rs", None),
    ("examples/common/mod.rs", None),
    ("benches/common/mod.rs", None),
    ("src/mod.rs", None),
    // A target's own file is named after the binary, example, bench or test.
    ("src/bin/helper.rs", None),
    ("crates/x/src/bin/utils.rs", None),
    ("examples/step1.rs", None),
    ("examples/01.rs", None),
    ("benches/part1.rs", None),
    ("tests/part1.rs", None),
    ("crates/x/tests/utils.rs", None),
    ("tests/common.rs", None),
    ("crates/x/benches/common/mod.rs", None),
    // ... but not a module of one, nor a `tests` module inside `src`.
    ("src/bin/tool/utils.rs", Some("utils")),
    ("examples/demo/utils.rs", Some("utils")),
    ("src/tests/common/mod.rs", Some("common")),
    // A letter alone is no number, and `rest` is a topic (REST).
    ("src/_a.rs", None),
    ("src/_1.rs", Some("_1")),
    ("src/api/rest.rs", None),
];

#[test]
fn a_module_name_without_a_topic_is_named() {
    let config = SrpConfig::default();
    for (path, expected) in CASES {
        let found = topicless_module(path, &roots(), &config);
        assert_eq!(found.as_deref(), *expected, "{path}");
    }
}

#[test]
fn the_lists_are_configurable() {
    let config = SrpConfig {
        topicless_names: vec!["glue".into()],
        split_names: vec!["half".into()],
        ..SrpConfig::default()
    };
    let named = |path| topicless_module(path, &roots(), &config);
    assert_eq!(named("src/glue.rs").as_deref(), Some("glue"));
    assert_eq!(named("src/half_2.rs").as_deref(), Some("half_2"));
    assert_eq!(named("src/utils.rs"), None);
    assert_eq!(named("src/part2.rs"), None);
}

/// A package may itself sit under a directory named `src` (rust-lang/rust
/// keeps its tools in `src/tools/<name>`): its target files are its own.
#[test]
fn a_package_under_a_src_directory_has_target_files_too() {
    let config = SrpConfig::default();
    let roots = crate::adapters::shared::crate_roots::CrateRoots::of(
        ["src/tools/x/src/lib.rs"].into_iter(),
        None,
    );
    for path in [
        "src/tools/x/tests/utils.rs",
        "src/tools/x/tests/common/mod.rs",
        "src/tools/x/examples/part1.rs",
    ] {
        assert_eq!(topicless_module(path, &roots, &config), None, "{path}");
    }
    let module = topicless_module("src/tools/x/src/tests/utils.rs", &roots, &config);
    assert_eq!(module.as_deref(), Some("utils"));
}

/// A run over one file has no crate root in its set, so nothing tells a
/// package's `tests/` from a module: such a file is not judged.
#[test]
fn without_known_package_roots_a_target_file_is_not_judged() {
    let config = SrpConfig::default();
    let none = crate::adapters::shared::crate_roots::CrateRoots::default();
    assert_eq!(
        topicless_module("src/tools/x/tests/utils.rs", &none, &config),
        None
    );
    assert_eq!(
        topicless_module("/home/me/src/p/tests/common.rs", &none, &config),
        None
    );
    let module = topicless_module("src/utils.rs", &none, &config);
    assert_eq!(module.as_deref(), Some("utils"));
}
