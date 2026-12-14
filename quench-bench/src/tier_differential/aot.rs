//! Verify native publication before comparing the image with the reference.
use super::{fail, run_command, Config, Outcome};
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
        Some(1) if built.declared_refusal => Err(Failure::Refused),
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
        let classify = |code, text: &str| {
            let built = super::super::captured(code, b"", text.as_bytes());
            publication(&built, missing, missing)
        };
        let reason = format!(
            "trace\nrefused: {}",
            "界".repeat(super::super::STDERR_EXCERPT_BYTES)
        );
        assert_eq!(classify(Some(1), &reason), Err(Failure::Refused));
        for code in [Some(1), None, Some(0)] {
            assert_eq!(classify(code, "compiler failed"), Err(Failure::Failed));
        }
        for code in [None, Some(0), Some(2)] {
            assert_eq!(classify(code, &reason), Err(Failure::Failed));
        }
    }

    #[test]
    fn a_truncated_line_cannot_create_a_refusal() {
        use super::super::{captured, STDERR_EXCERPT_BYTES};
        let message = format!(
            "compiler failed: {:width$}",
            "refused: ",
            width = STDERR_EXCERPT_BYTES
        );
        let built = captured(Some(1), b"", message.as_bytes());
        assert!(!built.declared_refusal);
    }
}
