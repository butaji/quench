//! Durable outcome views and comparisons; case outcomes are the report authority.
use crate::{Verdict, ratchet::RATCHET_ENGINE};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Writes `value` to `path` as pretty JSON; a serialization or write failure is reported as its text.
pub fn write_pretty_json(path: &std::path::Path, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    std::fs::write(path, bytes).map_err(|error| error.to_string())
}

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

pub fn outcome_report(outcomes: &[Value], provenance: Value) -> Value {
    let passed = outcomes
        .iter()
        .filter(|case| case["outcome"] == "pass")
        .count();
    let waived = outcomes
        .iter()
        .filter(|case| case["outcome"] != "pass" && case["waiver"].is_string())
        .count();
    let mut stages = BTreeMap::<String, (usize, usize)>::new();
    let mut families = BTreeMap::<String, usize>::new();
    for case in outcomes {
        let counts = stages
            .entry(case["stage"].as_str().unwrap().to_owned())
            .or_default();
        counts.0 += 1;
        counts.1 += usize::from(case["outcome"] == "pass");
        if let Some(reason) = case["reason"].as_str() {
            *families.entry(normalize_failure(reason)).or_default() += 1;
        }
    }
    let stages = stages
        .into_iter()
        .map(|(stage, (total, passed))| {
            (
                stage,
                json!({"passed":passed,"total":total,"failed":total-passed}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    json!({"schema":1,"engine":RATCHET_ENGINE,"provenance":provenance,
        "total":outcomes.len(),"passed":passed,"failed":outcomes.len()-passed,"waived":waived,
        "stages":stages,"families":families,"outcomes":outcomes})
}

fn case_outcomes(report: &Value) -> Result<BTreeMap<&str, &str>, String> {
    if report["schema"] != 1
        || report["engine"] != RATCHET_ENGINE
        || !report["provenance"].is_object()
    {
        return Err("expected a quench outcome report with provenance".into());
    }
    let outcomes = report["outcomes"]
        .as_array()
        .filter(|cases| !cases.is_empty())
        .ok_or("outcome report has no cases")?;
    if report["total"].as_u64() != Some(outcomes.len() as u64) {
        return Err("outcome report is incomplete".into());
    }
    let mut cases = BTreeMap::new();
    for case in outcomes {
        let path = case["path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .ok_or("case has no path")?;
        let outcome = case["outcome"]
            .as_str()
            .and_then(|label| Verdict::from_label(label, None, None))
            .ok_or_else(|| format!("unknown outcome: {path}"))?
            .label();
        if cases.insert(path, outcome).is_some() {
            return Err(format!("duplicate case: {path}"));
        }
    }
    let passed = cases.values().filter(|outcome| **outcome == "pass").count();
    if report["passed"].as_u64() != Some(passed as u64)
        || report["failed"].as_u64() != Some((cases.len() - passed) as u64)
    {
        return Err("outcome report counts disagree with cases".into());
    }
    Ok(cases)
}

/// Missing formerly passing cases are regressions too. A clean verdict also
/// requires matching inventories, including cases that have never passed.
pub fn compare_reports(before: &Value, after: &Value) -> Result<Vec<String>, String> {
    let baseline = case_outcomes(before)?;
    let current = case_outcomes(after)?;
    let regressions: Vec<_> = baseline
        .iter()
        .filter(|&(path, outcome)| *outcome == "pass" && current.get(path) != Some(&"pass"))
        .map(|(path, _)| (*path).to_owned())
        .collect();
    if regressions.is_empty() && !baseline.keys().eq(current.keys()) {
        return Err("outcome report inventories differ".into());
    }
    Ok(regressions)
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
    /// The report of two passing tests, `a` and `b`, from the before run.
    fn two_passing_report() -> Value {
        outcome_report(
            &[
                json!({"path":"a","stage":"114","outcome":"pass"}),
                json!({"path":"b","stage":"114","outcome":"pass"}),
            ],
            json!({"source_revision":"before"}),
        )
    }

    #[test]
    fn report_comparison_detects_failures_timeouts_crashes_and_missing_passes() {
        let before = two_passing_report();
        for outcome in ["fail", "timeout", "crash"] {
            let after = outcome_report(
                &[json!({"path":"a","stage":"114","outcome":outcome,"reason":"failure 42"})],
                json!({"source_revision":"after"}),
            );
            assert_eq!(compare_reports(&before, &after).unwrap(), ["a", "b"]);
        }
        assert!(compare_reports(&before, &before).unwrap().is_empty());
        let mut incomplete = before.clone();
        incomplete["total"] = json!(3);
        assert!(compare_reports(&before, &incomplete).is_err());
        let mut duplicate = before.clone();
        duplicate["outcomes"][1] = duplicate["outcomes"][0].clone();
        assert!(compare_reports(&before, &duplicate).is_err());
    }

    #[test]
    fn report_comparison_detects_lost_failures_and_inconsistent_counts() {
        let before = two_passing_report();
        let failed = json!({"path":"c","stage":"114","outcome":"fail","reason":"known failure"});
        let with_failure = outcome_report(
            &[
                before["outcomes"][0].clone(),
                before["outcomes"][1].clone(),
                failed,
            ],
            before["provenance"].clone(),
        );
        // A lost failure used to disappear from the pass-set-only comparison.
        assert!(compare_reports(&with_failure, &before).is_err());
        assert!(compare_reports(&before, &with_failure).is_err());
        assert!(
            compare_reports(&with_failure, &with_failure)
                .unwrap()
                .is_empty()
        );
        let mut wrong_count = before.clone();
        wrong_count["passed"] = json!(1);
        assert!(compare_reports(&before, &wrong_count).is_err());
        let mut empty_path = before.clone();
        empty_path["outcomes"][0]["path"] = json!("");
        assert!(compare_reports(&before, &empty_path).is_err());
    }
}
