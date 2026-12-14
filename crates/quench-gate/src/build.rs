//! Build the gate binaries together. The same host and runners select AOT at
//! execution time, so the modes share one Cargo feature graph and target.

#[path = "../../dep_info.rs"]
mod dep_info;

use crate::{
    config::{Config, PROFILE},
    lint::LINT,
    process,
    step::Verdict,
};
use std::{fs, path::Path, process::Command, time::SystemTime};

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

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

/// Cargo schedules every dependent of a dirty build script before knowing
/// whether its output changed. Finish the stencil library first on edits so
/// Cargo can compare its rmeta before scheduling the host. Keep cold builds
/// parallel. The full build below always decides freshness for all binaries.
fn stage_stencils(config: &Config) -> bool {
    if config.binary(NODE).is_err() {
        return false;
    }
    let library = config.target.join(PROFILE).join("libquench_stencils.rlib");
    let Some(built) = modified(&library) else {
        return true;
    };
    let inputs = fs::read_to_string(library.with_extension("d"))
        .ok()
        .and_then(|rule| dep_info::sources(&config.root, &config.target, &rule));
    inputs.is_some_and(|files| {
        files
            .iter()
            .filter_map(|path| modified(path))
            .any(|time| time > built)
    })
}

fn build(command: &mut Command) -> Result<(), String> {
    let built = process::run(command)?;
    if !built.success {
        return Err(built.excerpt());
    }
    Ok(())
}

pub fn run(config: &Config) -> Verdict {
    if stage_stencils(config) {
        build(&mut config.cargo_jobs("qstencils"))?;
    }
    let mut command = config.cargo("build");
    for &(package, bins) in PACKAGES {
        command.args(["-p", package]);
        for &bin in bins {
            command.args(["--bin", bin]);
        }
    }
    build(&mut command)?;
    let count: usize = PACKAGES.iter().map(|(_, bins)| bins.len()).sum();
    Ok(format!("{count} binaries including AOT support"))
}

#[test]
fn stage_only_changed_inputs_of_a_warm_build() {
    let mut config = Config::parse([]).unwrap();
    config.target =
        std::env::temp_dir().join(format!("quench-gate-staging-{}", std::process::id()));
    let dir = config.target.join(PROFILE);
    fs::create_dir(&config.target).unwrap();
    fs::create_dir(&dir).unwrap();
    assert!(!stage_stencils(&config));
    fs::write(dir.join(NODE), "").unwrap();
    assert!(stage_stencils(&config));
    let library = fs::File::create(dir.join("libquench_stencils.rlib")).unwrap();
    fs::write(dir.join("libquench_stencils.d"), "lib: Cargo.toml").unwrap();
    assert!(!stage_stencils(&config));
    library.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    assert!(stage_stencils(&config));
    fs::remove_dir_all(&config.target).unwrap();
}
