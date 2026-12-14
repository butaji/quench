//! Verify native publication before comparing the image with the reference.
use super::{Config, Outcome, fail, run_command};
use std::{fs, path::Path, process::Command};

/// Only a standalone residual image can supply the AOT observation.
pub(super) fn standalone(report: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(report) else {
        return false;
    };
    value["execution_mode"] == "residual" && value["engine_linked"] == false
}

pub(super) fn run(config: &Config, file: &Path) -> Option<Outcome> {
    let image = file.with_added_extension("aot");
    let report = image.with_added_extension("json");
    if image.exists() || report.exists() {
        fail(&format!("stale AOT output for {}", file.display()));
    }
    let mut compile = Command::new(&config.quench);
    compile
        .arg("compile")
        .arg(file)
        .arg("-o")
        .arg(&image)
        .arg("--report")
        .arg(&report);
    let built = run_command(compile, config.timeout);
    let ready = built.code == Some(0)
        && image.is_file()
        && fs::read(&report).is_ok_and(|bytes| standalone(&bytes));
    if !ready {
        eprintln!(
            "{}: no standalone AOT image. {}",
            file.display(),
            built.stderr.trim()
        );
    }
    let outcome = ready.then(|| run_command(Command::new(&image), config.timeout));
    let _ = fs::remove_file(&image);
    let _ = fs::remove_file(&report);
    outcome
}
