//! Durable outcome views and comparisons; case outcomes are the report authority.
use crate::Verdict;
use serde_json::{Value, json};

pub fn variant_report_path(
    root: &std::path::Path,
    path: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let directory = std::env::var_os("TEST262_CASE_REPORT_DIR")?;
    Some(
        std::path::PathBuf::from(directory)
            .join(crate::ratchet::relative_test_path(path, &root.join("test")))
            .with_extension("json"),
    )
}

pub fn write_variant_report(
    root: &std::path::Path,
    path: &std::path::Path,
    outcomes: &[crate::VariantOutcome],
) -> Result<(), String> {
    let Some(report) = variant_report_path(root, path) else {
        return Ok(());
    };
    if let Some(parent) = report.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let variants: Vec<_> = outcomes.iter().map(|record| {
        let compilation = record.compilation.as_ref().map(|compilation| compilation.units.iter().map(|unit| json!({
            "functions": unit.functions, "object_bytes": unit.object_bytes, "object": unit.object,
        })).collect::<Vec<_>>());
        json!({"variant":record.variant.name(),"outcome":record.outcome.label(),"reason":record.outcome.reason(),"native_units":compilation,
            "dynamic_source":record.compilation.as_ref().map(|compilation| compilation.dynamic_source),
            "native_rejections":record.compilation.as_ref().map(|compilation| compilation.rejections)})
    }).collect();
    std::fs::write(
        report,
        serde_json::to_vec(&variants).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

pub fn normalize_failure(reason: &str) -> String {
    mask_literals(&failure_message(reason))
}

/// The quoted message embedded after a `text:` or `message:` marker, else the first line.
fn failure_message(reason: &str) -> String {
    ["text: ", "message: "]
        .into_iter()
        .find_map(|marker| {
            let (_, rest) = reason.split_once(marker)?;
            serde_json::Deserializer::from_str(rest)
                .into_iter::<String>()
                .next()?
                .ok()
        })
        .unwrap_or_else(|| {
            reason
                .lines()
                .next()
                .unwrap_or("unknown failure")
                .to_owned()
        })
}

/// Replaces digit runs with `#` and quoted spans with an ellipsis, so volatile values compare equal.
fn mask_literals(message: &str) -> String {
    let mut normalized = String::new();
    let mut chars = message.chars().peekable();
    while let Some(character) = chars.next() {
        if character.is_ascii_digit() {
            normalized.push('#');
            while chars.peek().is_some_and(char::is_ascii_digit) {
                chars.next();
            }
        } else if let Some((close, replacement)) = match character {
            '\'' => Some(('\'', "'…'")),
            '"' => Some(('"', "\"…\"")),
            '«' => Some(('»', "«…»")),
            _ => None,
        } {
            normalized.push_str(replacement);
            for next in chars.by_ref() {
                if next == close {
                    break;
                }
            }
        } else {
            normalized.push(character);
        }
    }
    normalized
}

/// Preserve signal termination even when a worker produces no diagnostic.
pub fn process_failure(status: std::process::ExitStatus, stderr: String) -> String {
    let reason = stderr.trim();
    if status.code().is_none() || reason.is_empty() {
        format!("case process exited with {status}: {reason}")
    } else {
        reason.to_owned()
    }
}

/// The verdict of a failure reason: a timeout or a crash when the reason says so, else a failure.
pub fn classify_outcome(reason: &str) -> Verdict {
    if reason.starts_with("timed_out") || reason.starts_with("test timed out") {
        Verdict::Timeout
    } else if reason.contains("process exited")
        || reason.contains("signal:")
        || reason.contains("panicked at")
    {
        Verdict::Crash
    } else {
        Verdict::Fail {
            reason: reason.to_owned(),
        }
    }
}

/// The raw case outcome; a waived failure keeps it and names its waiver group.
pub fn case_outcome(
    path: String,
    stage: String,
    result: &Result<(), String>,
    waiver: Option<&str>,
) -> Value {
    let mut case = match result {
        Ok(()) => json!({"path":path,"stage":stage,"outcome":Verdict::Pass.label()}),
        Err(reason) => {
            json!({"path":path,"stage":stage,"outcome":classify_outcome(reason).label(),"reason":reason})
        }
    };
    if let Some(waiver) = waiver {
        case["waiver"] = json!(waiver);
    }
    case
}

/// The HEAD commit of the repository at `directory`, or of the working directory when `None`.
pub fn git_head(directory: Option<&std::path::Path>) -> Option<String> {
    let mut command = std::process::Command::new("git");
    if let Some(directory) = directory {
        command.arg("-C").arg(directory);
    }
    command
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn source_provenance() -> (String, bool) {
    let revision = git_head(None).unwrap_or_else(|| "unknown".into());
    let dirty = std::process::Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_none_or(|output| !output.status.success() || !output.stdout.is_empty());
    (revision, dirty)
}

pub fn write_json(path: std::path::PathBuf, value: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create {}: {error}", parent.display()))?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, format!("{value}\n"))
        .map_err(|error| format!("write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, &path).map_err(|error| {
        format!(
            "replace Test262 report {} with {}: {error}",
            path.display(),
            temporary.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn empty_worker_stderr_preserves_signal_failure() {
        use std::os::unix::process::ExitStatusExt;
        let reason = process_failure(std::process::ExitStatus::from_raw(9), String::new());
        assert!(reason.contains("signal"));
        assert_eq!(classify_outcome(&reason).label(), "crash");
        let reason = process_failure(
            std::process::ExitStatus::from_raw(1 << 8),
            "TypeError: bad receiver".into(),
        );
        assert_eq!(reason, "TypeError: bad receiver");
        assert_eq!(classify_outcome(&reason).label(), "fail");
    }
    #[test]
    fn preserves_process_failure_classifications() {
        for (reason, expected) in [
            ("test timed out after 30ms", "timeout"),
            ("timed_out after 1ms", "timeout"),
            ("case process exited with signal: 6", "crash"),
            ("thread panicked at source.rs", "crash"),
            ("TypeError: bad receiver", "fail"),
        ] {
            assert_eq!(classify_outcome(reason).label(), expected);
        }
    }
    #[test]
    fn clusters_message_without_debug_heap_identity() {
        for value in [17, 92] {
            let reason = format!(
                "JsError {{ text: \"Expected SameValue(«{value}», «false») at 'fixture-{value}.js'\", thrown: Some(heap({value})) }}"
            );
            assert_eq!(
                normalize_failure(&reason),
                "Expected SameValue(«…», «…») at '…'"
            );
        }
    }
}
