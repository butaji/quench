//! The AOT conformance sub-steps (`--suites`): test262 and the WebAssembly spec suite, run with
//! their AOT option. Each pass count is held to its ratchet (`aot-test262.txt`, `aot-wasm.txt`):
//! a count below its ratchet fails; a higher one raises the ratchet.

use std::{fs, path::Path};

use super::fresh;
use crate::conformance::{
    TEST262_RATCHET_VARIABLE, TEST262_REPORT_VARIABLE, TEST262_ROOT, TEST262_ROOT_VARIABLE,
    TEST262_TIMEOUT_MS, TEST262_TIMEOUT_VARIABLE, WASM_ROOT, WASM_TIMEOUT_MS,
    WASM_TIMEOUT_VARIABLE, report_path,
};
use crate::ratchet::COMMENT;
use crate::{
    build::{TEST262_SUITE, WASM_SUITE},
    config::Config,
    process,
};

const RATCHET_DIRECTORY: &str = "crates/quench-tier-corpus";
const TEST262_RATCHET: &str = "aot-test262.txt";
const WASM_RATCHET: &str = "aot-wasm.txt";
const AOT_OPTION: &str = "--aot";
const REPORT_OPTION: &str = "--report";
const PASSED_KEY: &str = "passed";
const TEST262_CASE_VARIABLE: &str = "TEST262_CASE_REPORT_DIR";

/// The `passed` count of a runner's JSON report. A failing runner's exit status is not a failure:
/// its report says what passed.
fn passed(report: &Path) -> Result<u64, String> {
    let text =
        fs::read_to_string(report).map_err(|error| format!("{}: {error}", report.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", report.display()))?;
    json[PASSED_KEY]
        .as_u64()
        .ok_or_else(|| format!("{}: no `{PASSED_KEY}` count", report.display()))
}

/// The count a ratchet file holds: its one data line.
fn ratchet_count(path: &Path) -> Result<u64, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with(COMMENT))
        .unwrap_or_default();
    line.parse()
        .map_err(|_| format!("{}: `{line}` is not a count", path.display()))
}

/// Holds `passed` to the ratchet `file`: below it fails, above it raises the ratchet.
fn hold(config: &Config, file: &str, what: &str, count: u64) -> Result<String, String> {
    let path = config.root.join(RATCHET_DIRECTORY).join(file);
    let limit = ratchet_count(&path)?;
    if count < limit {
        return Err(format!(
            "{what}: {count} AOT passes, below the ratchet {limit}"
        ));
    }
    if count > limit {
        let text = format!(
            "# AOT {what} pass count: raised by `quench-gate aot --suites`; never lowered.\n{count}\n"
        );
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(format!(
        "{what}: {count} AOT passes (ratchet {})",
        count.max(limit)
    ))
}

fn test262(config: &Config) -> Result<String, String> {
    let runner = config.binary(TEST262_SUITE)?;
    let report = report_path(config, "test262.aot.json");
    let cases = report_path(config, "test262.aot.cases");
    fresh(&cases)?;
    process::run(
        config
            .command(&runner)
            .arg(AOT_OPTION)
            .env(TEST262_ROOT_VARIABLE, config.root.join(TEST262_ROOT))
            .env(TEST262_REPORT_VARIABLE, &report)
            .env(TEST262_CASE_VARIABLE, &cases)
            .env(
                TEST262_RATCHET_VARIABLE,
                report_path(config, "ratchet.aot.json"),
            )
            .env(TEST262_TIMEOUT_VARIABLE, TEST262_TIMEOUT_MS),
    )?;
    hold(config, TEST262_RATCHET, "test262", passed(&report)?)
}

fn wasm(config: &Config) -> Result<String, String> {
    let runner = config.binary(WASM_SUITE)?;
    let report = report_path(config, "wasm.aot.json");
    process::run(
        config
            .command(&runner)
            .arg(AOT_OPTION)
            .arg(REPORT_OPTION)
            .arg(&report)
            .arg(config.root.join(WASM_ROOT))
            .env(WASM_TIMEOUT_VARIABLE, WASM_TIMEOUT_MS),
    )?;
    hold(config, WASM_RATCHET, "wasm", passed(&report)?)
}

/// Both sub-steps: their report lines, or their failures.
pub fn run(config: &Config) -> Result<String, String> {
    let mut lines = Vec::new();
    let mut failures = Vec::new();
    for result in [test262(config), wasm(config)] {
        match result {
            Ok(line) => lines.push(line),
            Err(error) => failures.push(error),
        }
    }
    if failures.is_empty() {
        Ok(lines.join("\n"))
    } else {
        Err(failures.join("\n"))
    }
}
