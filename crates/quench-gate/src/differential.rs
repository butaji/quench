//! Step `differential`: the cross-tier differential. `quench-bench --tier-differential` runs seeded
//! generated programs and every fixture in `crates/quench-tier-corpus/fixtures` under the
//! interpreter, the b-jit, the u-jit, the default tiers and AOT; every mode must exit and print
//! alike. Where a `tier-stress` build of `quench` sits in the target directory's `tier-stress`
//! directory (`cargo build --profile experiment -p quench --features tier-stress --target-dir
//! <target>/tier-stress`), it joins as a checked leg and its forced guards run as well. Alone: `quench-gate --only differential`.

use crate::{
    build::{BENCH, NODE},
    config::Config,
    process,
    step::Verdict,
};

const FIXTURES: &str = "crates/quench-tier-corpus/fixtures";
const SEED: &str = "1";
const COUNT: &str = "20";
/// The target directory, under the gate's, the `tier-stress` build sits in.
const STRESS_TARGET: &str = "tier-stress";
const FORCE_GUARDS: &str = "8";

pub fn run(config: &Config) -> Verdict {
    let mut command = config.command(config.binary(BENCH)?);
    command
        .arg("--tier-differential")
        .arg("--quench")
        .arg(config.binary(NODE)?)
        .args(["--seed", SEED, "--count", COUNT])
        .args(["--fixtures", FIXTURES]);
    if let Ok(stress) = config.binary_in(STRESS_TARGET, NODE) {
        command
            .arg("--stress-bin")
            .arg(stress)
            .args(["--force-guards", FORCE_GUARDS]);
    }
    let finished = process::run(&mut command)?;
    if finished.success {
        Ok(finished
            .stdout
            .lines()
            .last()
            .unwrap_or_default()
            .to_owned())
    } else {
        Err(finished.excerpt())
    }
}
