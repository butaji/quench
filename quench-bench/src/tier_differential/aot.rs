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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    Refused,
    Failed,
}

fn publication(built: &Outcome, image: &Path, report: &Path) -> Result<(), Failure> {
    match built.code {
        Some(1)
            if built
                .stderr
                .lines()
                .any(|line| line.starts_with("refused: ")) =>
        {
            Err(Failure::Refused)
        }
        Some(0) if image.is_file() && fs::read(report).is_ok_and(|bytes| standalone(&bytes)) => {
            Ok(())
        }
        _ => Err(Failure::Failed),
    }
}

pub(super) fn run(config: &Config, file: &Path) -> Result<Outcome, Failure> {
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
    let ready = publication(&built, &image, &report);
    if ready.is_err() {
        eprintln!(
            "{}: no standalone AOT image. {}",
            file.display(),
            built.stderr.trim()
        );
    }
    let outcome = ready.map(|()| run_command(Command::new(&image), config.timeout));
    let _ = fs::remove_file(&image);
    let _ = fs::remove_file(&report);
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_declared_refusals_are_coverage_gaps() {
        let missing = Path::new("");
        let mut built = Outcome {
            code: Some(1),
            stdout: String::new(),
            stderr: "refused: unknown input".into(),
            engaged: None,
        };
        assert_eq!(publication(&built, missing, missing), Err(Failure::Refused));
        built.stderr = "compiler failed".into();
        for code in [Some(1), None, Some(0)] {
            built.code = code;
            assert_eq!(publication(&built, missing, missing), Err(Failure::Failed));
        }
    }
}
