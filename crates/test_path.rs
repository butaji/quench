//! Test module and crate names shared by build input selection and production linting.
use std::path::Path;

const TESTS: &str = "tests";
const TESTS_SUFFIX: &str = "_tests";
const BENCHMARK: &str = "primitive_bench";
/// Crates that exist only to test or measure Quench.
const TEST_CRATES: &[&str] = &["quench-test262", "quench-node-test", "quench-wasm-test"];
pub(super) const RUST_SUFFIX: &str = ".rs";

/// Whether a file's own path says it holds only tests or benchmarks.
pub fn named_as_test(file: &Path) -> bool {
    file.components()
        .filter_map(|part| part.as_os_str().to_str())
        .map(|part| part.strip_suffix(RUST_SUFFIX).unwrap_or(part))
        .any(|part| {
            part == TESTS
                || part == BENCHMARK
                || part.ends_with(TESTS_SUFFIX)
                || TEST_CRATES.contains(&part)
        })
}
