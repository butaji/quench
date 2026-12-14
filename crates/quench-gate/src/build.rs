//! Build the gate binaries together. The same host and runners select AOT at
//! execution time, so the modes share one Cargo feature graph and target.

use crate::{config::Config, lint::LINT, process, step::Verdict};

/// The JavaScript host the kernels run on.
pub const NODE: &str = "quench";

/// The test262 runners: the whole suite, and one test.
pub const TEST262_SUITE: &str = "run-all";
pub const TEST262_CASE: &str = "run-test";
/// The WebAssembly spec-suite runner.
pub const WASM_SUITE: &str = "run";
/// The benchmark and cross-tier differential runner (`differential`).
pub const BENCH: &str = "quench-bench";

/// Select only the owning packages. Selecting the whole workspace also
/// enables unrelated crates' default features on the runtime graph.
const PACKAGES: &[(&str, &[&str])] = &[
    (LINT, &[LINT]),
    (NODE, &[NODE]),
    ("quench-test262", &[TEST262_SUITE, TEST262_CASE]),
    ("quench-wasm-test", &[WASM_SUITE]),
    (BENCH, &[BENCH]),
];

pub fn run(config: &Config) -> Verdict {
    let mut command = config.cargo("build");
    for &(package, bins) in PACKAGES {
        command.args(["-p", package]);
        for &bin in bins {
            command.args(["--bin", bin]);
        }
    }
    let built = process::run(&mut command)?;
    if !built.success {
        return Err(built.excerpt());
    }
    let count: usize = PACKAGES.iter().map(|(_, bins)| bins.len()).sum();
    Ok(format!("{count} binaries including AOT support"))
}
