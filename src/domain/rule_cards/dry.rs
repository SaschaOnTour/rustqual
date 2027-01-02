//! Rule cards for the DRY dimension (DRY-*).

use super::RuleCard;

pub(super) const CARDS: &[RuleCard] = &[
    RuleCard {
        id: "DRY-001",
        title: "Duplicate function detected",
        detects: "Two or more functions whose normalized bodies are at least \
            similarity_threshold alike (default 0.85; exact duplicates score \
            1.0). Runs on test code too. Normalisation erases literal values \
            and renames locals and parameters positionally, but keeps the \
            names in call position — a called function, a method, a field — \
            so two bodies that call different functions are different bodies. \
            A qualified callee (mod::f(x)) is the one exception: it \
            contributes no token at all. Similarity is the Jaccard index of \
            the two bodies' token counts, so it ignores token order. Every \
            pair at or above the threshold is found, whatever the size of the \
            project. Exact copies are compared once: a near-duplicate finding \
            has two sides and names every exact copy on each.",
        why: "Parallel copies drift: a fix lands in one and not the other, \
            and reviewers must diff by eye to see whether they still match.",
        fix: "Extract one shared helper and call it from every site. For \
            deliberate mirror pairs (encode/decode, serialize/deserialize), \
            mark one side with // qual:inverse(other_fn) instead.",
        suppress: "// qual:allow(dry, duplicate) reason: \"…\". On a \
            near-duplicate, mark every exact copy on one side; a marker on \
            only one of two identical twins leaves the finding standing.",
        config: "[duplicates] similarity_threshold, min_tokens, min_lines, \
            ignore_trait_impls; [tests] min_tokens for test code.",
    },
    RuleCard {
        id: "DRY-002",
        title: "Dead code detected",
        detects: "A function never called: in production code 'uncalled' (no \
            callers at all) or 'testonly' (only tests reach it), in test code \
            'uncalled' (no test reaches it; test code calling test code is a \
            use, and the roots are the tests and functions an attribute macro \
            stands on). A name starting with _ is deliberately unused. Macro bodies are scanned, so calls inside vec!/format!/rsx! \
            count as references. A macro that applies a metavariable \
            ($test(&$make())), or forwards one to a macro that does, calls \
            what its invocation names at that position — the functions a \
            run_suite!(make; a, b) really runs arrive as bare names nothing \
            syntactic marks as calls. An import or a pub use is \
            not a call: a re-exported function nothing calls is dead, and a \
            genuine entry point for code outside the workspace says qual:api. \
            A renamed import is followed, so a call to the alias — bare, or \
            qualified by the module that re-exports it — counts for the \
            function it stands for; Type::alias() is an associated function \
            and does not. A function used as a value (let f = work, [work], \
            vec![work]) is in use, unless a local of that name is in scope. \
            Named in a macro from another crate (criterion_group!(b, work)) it \
            is in use too; the workspace's own macro_rules! may only spell the \
            name, so there a bare name proves nothing. Functions that only \
            call each other, or themselves, are dead too; of those only the \
            public ones are reported, if there are any. Names are matched by bare name, so two \
            functions sharing one name pool — the check errs toward a missed \
            finding.",
        why: "Dead code is maintained, reviewed, and refactored without ever \
            running — pure carrying cost that also misleads readers about \
            what the system does.",
        fix: "Delete the function, or wire it to its intended caller. Public \
            API entry points: mark // qual:api. Integration-test helpers \
            living in src/: mark // qual:test_helper, or name their files in \
            [tests] helper_paths. In test code a marker excuses nothing: \
            delete the helper or #[allow(dead_code)] it. What the linker, \
            the compiler or the test harness calls (#[no_mangle], \
            #[proc_macro], #[bench], …) is already exempt, and so is what \
            a framework's macro exports (#[wasm_bindgen], #[pymethods], …).",
        suppress: "// qual:api (public API) or // qual:test_helper — DRY-002 \
            is deliberately NOT suppressible via qual:allow(dry, …).",
        config: "[duplicates] detect_dead_code (default true). --scip <INDEX> \
            (from rust-analyzer scip) also finds one that shares its name \
            with something in use.",
    },
    RuleCard {
        id: "DRY-006",
        title: "Dead type or constant detected",
        detects: "A struct, enum, union, type alias, const or static that \
            nothing reaches: 'unused type' (no reference anywhere) or 'type test-only' \
            (only test code reaches it; in test code, a type no test reaches \
            is unused). References are counted by name across \
            the whole workspace, including inside macro bodies and attribute \
            arguments, and inside doc-test fences (that code is compiled by \
            cargo test). Being mentioned is not enough: a reference counts \
            only if whatever made it is reached in turn, so types that name \
            each other in a cycle of any length keep nothing alive. A type's \
            own impl blocks do not count either — carrying methods keeps \
            nothing alive, and what those methods name lives or dies with the \
            type. Neither does a use or pub use: an import is exposure, not a \
            reference, and a facade type nothing consumes is the finding. What \
            the import stands for is followed, though: a renamed import to the \
            type behind the alias, and a consumed variant to its enum, so \
            use Shape::* keeps Shape alive when a variant is used through the \
            import — bare, or qualified by the module that re-exports it — \
            while Kind::Circle or Ordering::Less is a use of that type, not \
            of the import (CamelCase names a type, unless a module of that \
            name is declared). \
            Names are matched by bare name, so a module and an enum called \
            Shape pool — the check errs toward a missed finding, never a \
            false one.",
        why: "An unused type is read, maintained and refactored like the rest \
            of the code while modelling nothing. rustc's own dead_code lint \
            stops at the crate boundary, so a pub type nobody in the workspace \
            uses stays invisible there.",
        fix: "Delete it, or wire it to its intended user. Public API types: \
            mark // qual:api — one marker on the entry point clears everything it \
            reaches. Types serving integration tests from src/: mark \
            // qual:test_helper. Deliberate exceptions: #[allow(dead_code)]. \
            Exports (#[no_mangle], #[used], #[export_name]) and a \
            #[global_allocator] are already exempt.",
        suppress: "// qual:api (public API) or // qual:test_helper — DRY-006 \
            is deliberately NOT suppressible via qual:allow(dry, …), matching \
            DRY-002.",
        config: "[duplicates] detect_dead_types (default true). Two blind \
            spots, both erring toward a finding: a file rustqual cannot parse \
            is dropped from the analysis (check stderr for parse warnings \
            before acting on a surprising batch), and content pulled in by \
            include! is never parsed at all. An unclosed doc fence errs the \
            other way — it leaks into the next item, suppressing findings.",
    },
    RuleCard {
        id: "DRY-003",
        title: "Duplicate code fragment",
        detects: "The same statement sequence repeated across function bodies, \
            in production and test code. Bodies are compared in windows of \
            min_statements statements (default 3) that reach min_tokens; \
            min_lines plays no part. One finding names every place that \
            shares the fragment. Local names are numbered per window, so a \
            run of matching windows is reported even where no single \
            renaming makes the whole run identical.",
        why: "Fragment-level copies are the early stage of DRY-001: each \
            repetition is a future divergence point.",
        fix: "Extract the fragment into a named function; if the copies vary \
            only in values, parameterize them.",
        suppress: "// qual:allow(dry, fragment) reason: \"…\" — every place of \
            the fragment lies in some function, and every pair of places in \
            different functions needs a marked end (or lies in a longer, \
            marked fragment), so a function holding two places may need two \
            markers. \
            A marker counts for a place when it sits within the annotation \
            window above a statement of the run of matching statements that \
            ends at the fragment's first statement there; a pair that lies \
            inside one longer fragment is left to that fragment.",
        config: "[duplicates] min_tokens, min_statements; [tests] min_tokens \
            for test code.",
    },
    RuleCard {
        id: "DRY-004",
        title: "Wildcard import (use module::*)",
        detects: "A glob import in production code. Prelude globs (any path \
            with a ::prelude segment) are skipped by this check's own logic; \
            test files are exempt.",
        why: "Globs hide where names come from, create silent collisions, \
            and let an upstream addition change this module's meaning.",
        fix: "Import the used names explicitly; group with braces if the \
            list is long.",
        suppress: "// qual:allow(dry, wildcard_imports) reason: \"…\".",
        config: "[duplicates] detect_wildcard_imports (default true).",
    },
    RuleCard {
        id: "DRY-005",
        title: "Repeated match pattern across functions",
        detects: "The same enum matched arm-by-arm in several functions \
            (3+ arms in 3+ places), in production and test code.",
        why: "Scattered matches over one enum mean every new variant demands \
            a synchronized edit in N places — a missed one is a logic bug.",
        fix: "Centralize the dispatch: one function owning the match, or move \
            the behavior into the enum as a method (one impl arm per \
            variant).",
        suppress: "// qual:allow(dry, repeated_matches) reason: \"…\".",
        config: "[duplicates] detect_repeated_matches (default true).",
    },
    RuleCard {
        id: "DRY-007",
        title: "Field filled but never read",
        detects: "A named field of a struct or an enum variant that no code \
            reads: 'unread field' (nothing does) or 'field test-only' (only \
            tests do, for a type of production code). Test code is judged too. Reading is an access (config.timeout, also to call a method \
            on it), taking it out in a pattern, Serialize, naming it in an \
            attribute of its type (#[error(\"no {path}\")]) and any derive not known \
            to leave the fields alone. Not reading is filling it in a struct \
            literal, by an assignment or by Deserialize, counting it up \
            (self.count += 1), and printing or copying it with Debug or Clone. \
            Names are matched by bare name; with --scip each place names the field \
            it means. A derived PartialEq counts as a read, unless the index \
            shows no place where production compares a value of the type.",
        why: "An unread field looks like a feature. A setting that is parsed and \
            never looked at changes nothing, and nobody is told. rustc reports \
            only private fields inside one crate.",
        fix: "Remove the field, or give it the effect it was meant to have. Where \
            only a comparison could read it, check first whether generic code, such \
            as a cache or a UI framework, gets a value of the type and compares it. \
            Fields code outside reads: mark // qual:api on the field or on its type. Values \
            kept only to be dropped: a leading underscore.",
        suppress: "// qual:api (public API) or // qual:test_helper, on the field or \
            its type, or #[allow(dead_code)]. Deliberately NOT suppressible via \
            qual:allow(dry, …), matching DRY-002 and DRY-006.",
        config: "[duplicates] detect_unread_fields (default true). Fields of tuples \
            (.0) are not judged, nor those of #[repr(C)] types.",
    },
];
