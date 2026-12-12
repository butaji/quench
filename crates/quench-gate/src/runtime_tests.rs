//! Running a filtered selection of one test suite (`Suite`: a package's test target and the prefix
//! its names carry), which must have matched at least one test: a filter that selects nothing proves
//! nothing.

use crate::{config::Config, process};

/// A cargo test target the gate runs, and the prefix its test names carry before the name the
/// known-failure lists use.
pub struct Suite {
    pub package: &'static str,
    pub target: &'static [&'static str],
    pub prefix: &'static str,
}

/// The core's library tests: they run programs, so they live in the engine crate, which links the
/// tiers (`quench-runtime-engine/src/core_tests`), under `core_tests::`.
pub const CORE: Suite = Suite {
    package: "quench-runtime-engine",
    target: &["--lib"],
    prefix: "core_tests::",
};
/// The engine's own library tests.
pub const ENGINE: Suite = Suite {
    package: "quench-runtime-engine",
    target: &["--lib"],
    prefix: "",
};
/// The core's structural guards (`quench-runtime/tests/staged_guards`).
pub const STAGED_GUARDS: Suite = Suite {
    package: "quench-runtime",
    target: &["--test", "staged_guards"],
    prefix: "",
};

const TEST_PREFIX: &str = "test ";
const RESULT_SEPARATOR: &str = " ... ";
const PASSED: &str = "ok";
const FAILED: &str = "FAILED";
/// The line libtest ends a finished run with; a run without it died before reporting every test.
const SUMMARY: &str = "test result: ";

/// What one run of the selected tests reported, by test name.
pub struct Tally {
    pub passed: Vec<String>,
    pub failed: Vec<String>,
    /// The end of the run's output, for a report.
    pub excerpt: String,
}

/// The tests of `suite` the cargo test output reports under `outcome`, by their names past the
/// suite's prefix.
fn named(output: &str, suite: &Suite, outcome: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix(TEST_PREFIX)?.split_once(RESULT_SEPARATOR))
        .filter(|(_, result)| *result == outcome)
        .filter_map(|(name, _)| name.strip_prefix(suite.prefix))
        .map(str::to_owned)
        .collect()
}

/// `cargo test` of `suite`'s target selecting the names that contain any of `filters` past its
/// prefix, or the whole suite.
fn command(
    config: &Config,
    suite: &Suite,
    profile: &str,
    filters: &[&str],
) -> std::process::Command {
    let mut command = config.cargo_in("test", profile);
    command
        .args(["-p", suite.package])
        .args(suite.target)
        .arg("--");
    match filters {
        [] => command.arg(suite.prefix),
        _ => command.args(
            filters
                .iter()
                .map(|filter| format!("{}{filter}", suite.prefix)),
        ),
    };
    command
}

/// Runs every test of `suite` whose name contains any of `filters` past its prefix. A run that
/// matched no test, or that ended without its summary (a failed build, a crashed test binary), is an
/// error; test failures are the caller's to judge.
pub fn tally(
    config: &Config,
    suite: &Suite,
    profile: &str,
    filters: &[&str],
) -> Result<Tally, String> {
    let finished = process::run(&mut command(config, suite, profile, filters))?;
    let (passed, failed) = (
        named(&finished.stdout, suite, PASSED),
        named(&finished.stdout, suite, FAILED),
    );
    if !finished
        .stdout
        .lines()
        .any(|line| line.starts_with(SUMMARY))
    {
        return Err(format!(
            "the {} test run ended without its summary:\n{}",
            suite.package,
            finished.excerpt()
        ));
    }
    if passed.is_empty() && failed.is_empty() {
        return Err(format!("no {} test matched {filters:?}", suite.package));
    }
    Ok(Tally {
        passed,
        failed,
        excerpt: finished.excerpt(),
    })
}

/// Runs the selection, every test of which must pass; returns how many did.
pub fn run(config: &Config, suite: &Suite, filters: &[&str]) -> Result<usize, String> {
    let tally = tally(config, suite, crate::config::PROFILE, filters)?;
    if tally.failed.is_empty() {
        Ok(tally.passed.len())
    } else {
        Err(tally.excerpt)
    }
}
