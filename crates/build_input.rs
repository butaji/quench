//! Source ownership for the engine build ID and the stencil fallback graph.
use std::path::Path;

#[path = "test_path.rs"]
mod test_path;

// These cfg(test) and test-support modules have ordinary names. Keep them
// scoped to their declaring crate. In particular, src/trace.rs ships.
const CORE_TEST_MODULES: &[&str] = &[
    "quench-runtime/src/test_host.rs",
    "quench-runtime/src/test_support.rs",
    "quench-runtime/src/staged/test_words.rs",
    "quench-runtime/src/staged/trace.rs",
    "quench-runtime/src/vm/tier_policy/test_support.rs",
    "quench-runtime/src/staged/abstract_program/dependencies.rs",
    "quench-runtime/src/staged/op_laws.rs",
    "quench-runtime/src/staged/test_frame.rs",
    "quench-runtime/src/staged/test_frame/callouts.rs",
    "quench-runtime/src/staged/test_frame/scope.rs",
];

#[derive(Debug, PartialEq, Eq)]
pub enum BuildInput {
    Runtime,
    Stencil,
    Test,
}

impl BuildInput {
    /// Classify a source path relative to its crate. Keep unknown assets in the
    /// build identity, including new text files alongside the staged test ledgers.
    pub fn of(path: &Path) -> Self {
        if test_path::named_as_test(path)
            || path == Path::new("src/test_oracle.rs")
            || CORE_TEST_MODULES.iter().any(|name| path.ends_with(name))
            || staged_test_ledger(path)
        {
            Self::Test
        } else if path.ends_with("quench-runtime/src/staged/stencil_rows.rs")
            || path
                .ancestors()
                .any(|p| p.ends_with("quench-runtime/src/staged/stencil_rows"))
        {
            // Mounted only by quench-bjit/stencils/staged.rs under cfg(stencil_build).
            // The stencil compiler tracks this projection independently of the engine.
            Self::Stencil
        } else {
            Self::Runtime
        }
    }
}

fn staged_test_ledger(path: &Path) -> bool {
    path.parent()
        .is_some_and(|p| p.ends_with("quench-runtime/src/staged"))
        && matches!(
            path.file_name().and_then(|name| name.to_str()),
            Some(
                "core_check_debt.txt"
                    | "derivation_debt.txt"
                    | "edge_sites.txt"
                    | "fixpoint_debt.txt"
                    | "knob_fact_table.txt"
                    | "meaning_debt.txt"
                    | "semantics_debt.txt"
                    | "stage_debt.txt"
            )
        )
}

#[test]
fn classifies_inputs_by_consumer() {
    use BuildInput::{Runtime, Stencil, Test};
    for (path, expected) in [
        ("src/tests.rs", Test),
        ("src/core_tests/vm/program.js", Test),
        ("src/dispatch_tests.rs", Test),
        ("../quench-runtime/src/staged/derivation_debt.txt", Test),
        ("src/test_oracle.rs", Test),
        ("src/dispatch_fast/primitive_bench/activations.rs", Test),
        ("../quench-runtime/src/staged/trace.rs", Test),
        ("../quench-runtime/src/staged/abstract_program/dependencies.rs", Test),
        ("../quench-runtime/src/staged/op_laws.rs", Test),
        ("../quench-runtime/src/staged/test_frame.rs", Test),
        ("../quench-runtime/src/staged/test_frame/callouts.rs", Test),
        ("../quench-runtime/src/staged/test_frame/scope.rs", Test),
        ("../other-crate/src/staged/op_laws.rs", Runtime),
        ("../quench-runtime/src/trace.rs", Runtime),
        ("src/staged/trace.rs", Runtime),
        ("src/test_runner.rs", Runtime),
        ("src/contests.rs", Runtime),
        ("src/staged/derivation_debt.txt", Runtime),
        ("../quench-runtime/src/staged/other_debt.txt", Runtime),
        ("../quench-runtime/src/staged/numeric.rs", Runtime),
        ("../quench-runtime/src/staged/stencil_rows.rs", Stencil),
        ("../quench-runtime/src/staged/stencil_rows", Stencil),
        ("../quench-runtime/src/staged/stencil_rows/keys.rs", Stencil),
        ("../quench-runtime/src/staged/stencil_rows/tests.rs", Test),
        (
            "../quench-runtime/src/staged/stencil_rows_extra.rs",
            Runtime,
        ),
        ("src/staged/stencil_rows.rs", Runtime),
        ("stencils/rows.rs", Runtime),
    ] {
        assert_eq!(BuildInput::of(Path::new(path)), expected, "{path}");
    }
}
