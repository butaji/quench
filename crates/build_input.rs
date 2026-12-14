//! The engine build ID and the stencil fallback graph share the same test boundary.
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum BuildInput {
    Runtime,
    Test,
}

impl BuildInput {
    /// Classify a source path relative to its crate. Keep unknown assets in the
    /// build identity, including new text files alongside the staged test ledgers.
    pub fn of(path: &Path) -> Self {
        if path.components().any(|part| {
            let name = part.as_os_str().to_string_lossy();
            let stem = name.strip_suffix(".rs").unwrap_or(&name);
            stem == "tests" || stem.ends_with("_tests")
        }) || (path
            .parent()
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
                        | "stage_debt.txt",
                )
            ))
        {
            Self::Test
        } else {
            Self::Runtime
        }
    }
}

#[test]
fn only_test_inputs_leave_the_build_identity() {
    use BuildInput::{Runtime, Test};
    for (path, expected) in [
        ("src/tests.rs", Test),
        ("src/core_tests/vm/program.js", Test),
        ("src/dispatch_tests.rs", Test),
        ("../quench-runtime/src/staged/derivation_debt.txt", Test),
        ("src/contests.rs", Runtime),
        ("src/staged/derivation_debt.txt", Runtime),
        ("../quench-runtime/src/staged/other_debt.txt", Runtime),
        ("../quench-runtime/src/staged/numeric.rs", Runtime),
        ("stencils/rows.rs", Runtime),
    ] {
        assert_eq!(BuildInput::of(Path::new(path)), expected, "{path}");
    }
}
