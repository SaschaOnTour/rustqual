//! Which module names say nothing about their content (SRP-004).

use crate::adapters::analyzers::srp::names::topicless_module;
use crate::config::sections::SrpConfig;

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
    // ... but not a module of one, nor a `tests` module inside `src`.
    ("src/bin/tool/utils.rs", Some("utils")),
    ("examples/demo/utils.rs", Some("utils")),
    ("src/tests/part_a.rs", Some("part_a")),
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
        let found = topicless_module(path, &config);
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
    assert_eq!(
        topicless_module("src/glue.rs", &config).as_deref(),
        Some("glue")
    );
    assert_eq!(
        topicless_module("src/half_2.rs", &config).as_deref(),
        Some("half_2")
    );
    assert_eq!(topicless_module("src/utils.rs", &config), None);
    assert_eq!(topicless_module("src/part2.rs", &config), None);
}
