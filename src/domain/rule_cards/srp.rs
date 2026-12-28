//! Rule cards for the SRP dimension (SRP-*).

use super::RuleCard;

pub(super) const CARDS: &[RuleCard] = &[
    RuleCard {
        id: "SRP-001",
        title: "Struct may violate Single Responsibility Principle",
        detects: "A struct whose composite smell score crosses \
            smell_threshold — inputs: field count (max_fields), method count \
            (max_methods), fan-out (max_fan_out), and LCOM4 cohesion \
            (lcom4_threshold). Also fires on test-file structs (a \
            god-fixture is a real smell), at production thresholds.",
        why: "A struct accumulating fields, methods, and dependencies has \
            several reasons to change; every change risks the unrelated \
            responsibilities sharing its state.",
        fix: "Split along the LCOM4 method clusters: each disconnected \
            cluster of methods+fields is a candidate type. Extract \
            collaborating field groups into sub-structs the original \
            composes.",
        suppress: "// qual:allow(srp, god_struct) reason: \"…\".",
        config: "[srp] smell_threshold, max_fields, max_methods, \
            max_fan_out, lcom4_threshold, weights.",
    },
    RuleCard {
        id: "SRP-002",
        title: "Module has excessive production code length",
        detects: "A file longer than file_length (default 300 lines). Blank \
            lines, comments and items marked #[cfg(test)] do not count; code \
            after such an item does. Test \
            files are checked too, at [tests].file_length (defaults to the \
            production value). Production files additionally fire when they \
            contain more than max_independent_clusters unrelated \
            free-function groups (module cohesion; production-only).",
        why: "A long file is where unrelated concerns quietly co-locate; \
            independent clusters in one module are separate modules wearing \
            one name.",
        fix: "Split along behavior seams into focused modules; the \
            independent clusters named by the finding are the natural cut \
            lines.",
        suppress: "// qual:allow(srp, file_length=N) reason: \"…\" — or the \
            max_independent_clusters=N target for the cluster variant; pins \
            re-fire above N.",
        config: "[srp] file_length, max_independent_clusters, \
            min_cluster_statements; [tests] file_length for test files.",
    },
    RuleCard {
        id: "SRP-003",
        title: "Function has too many parameters — reduce parameter count",
        detects: "A function signature with more than max_parameters \
            parameters (default 5).",
        why: "Long parameter lists are a missing type: callers pass loose \
            values whose relationships and invariants nothing checks.",
        fix: "Group related parameters into a struct (often revealing a \
            domain concept), or split the function if the parameters serve \
            different jobs.",
        suppress: "// qual:allow(srp, max_parameters=N) reason: \"…\" — pin \
            re-fires above N.",
        config: "[srp] max_parameters (default 5).",
    },
    RuleCard {
        id: "SRP-004",
        title: "Module name says nothing about its content",
        detects: "A module named only by a word of topicless_names (misc, \
            helpers, utils, common, other, extra, …), alone or numbered (utils2, misc_b), \
            by a word of split_names with a number or letter (part2, phase_1, \
            part_a), or by a number alone. A file is named by its stem, a \
            mod.rs by its directory; a trailing _tests is cut off first. \
            Crate roots (also src/bin/<name>.rs and the files directly in \
            tests/, examples/, benches/) and the common/mod.rs beside them are \
            not judged.",
        why: "Such a name is usually where a too-long file was cut in two. It \
            tells a reader nothing about what is inside, and it gives the \
            next piece of code no reason to go anywhere else.",
        fix: "Name the module after what its code does. If no such name fits, \
            the code serves several topics: split it by topic, not by size.",
        suppress: "// qual:allow(srp, topicless_name) reason: \"…\" anywhere \
            in the file.",
        config: "[srp] topicless_names, split_names.",
    },
];
