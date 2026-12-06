//! Reads and atomically writes checkpoints, decisions and JSON, and hashes artifacts.

use super::*;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn report_paths(state: &Checkpoint) -> Vec<FileIdentity> {
    std::iter::once(state.initial_report.clone())
        .chain(
            state
                .top_up_batches
                .iter()
                .filter(|&batch| batch.state == BatchState::Complete)
                .map(|batch| FileIdentity {
                    path: batch.report.clone(),
                    sha256: batch.report_sha256.clone().unwrap_or_default(),
                }),
        )
        .collect()
}

pub(super) fn top_up_report_path(checkpoint: &Path, fixture: &str, ordinal: usize) -> PathBuf {
    let parent = checkpoint.parent().unwrap_or_else(|| Path::new("."));
    let stem = checkpoint
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("task61-gate");
    parent
        .join(format!("{stem}-topups"))
        .join(format!("{fixture}-batch-{ordinal}.json"))
}

pub(super) fn persist(path: &Path, state: &mut Checkpoint) -> Result<(), String> {
    state.updated_unix_ns = now_ns();
    write_checkpoint(path, state)
}

pub(super) fn write_decision(
    checkpoint_path: &Path,
    decision: &DecisionReport<'_>,
) -> Result<(), String> {
    let path = checkpoint_path.with_extension("decision.json");
    let temporary = path.with_extension("decision.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(decision).unwrap())
        .map_err(|error| format!("cannot write decision {}: {error}", temporary.display()))?;
    fs::rename(&temporary, &path)
        .map_err(|error| format!("cannot replace decision {}: {error}", path.display()))
}

pub(super) fn write_checkpoint(path: &Path, state: &Checkpoint) -> Result<(), String> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create checkpoint directory: {error}"))?;
    }
    let temporary = path.with_extension("checkpoint.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(state).unwrap())
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    fs::rename(&temporary, path)
        .map_err(|error| format!("cannot replace checkpoint {}: {error}", path.display()))
}

pub(super) fn read_checkpoint(path: &Path) -> Result<Checkpoint, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("invalid checkpoint JSON: {error}"))
}

pub(super) fn read_json(path: &Path) -> Result<Value, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid JSON in {}: {error}", path.display()))
}

pub(super) fn required_string<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing string field {field}"))
}

pub(super) fn required_path(value: &Value, field: &str) -> Result<PathBuf, String> {
    Ok(PathBuf::from(required_string(value, field)?))
}

pub(super) fn required_u64(value: &Value, field: &str) -> Result<u64, String> {
    value
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing integer field {field}"))
}

pub(super) fn sha256(path: &Path) -> Result<String, String> {
    let output = Command::new("shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .or_else(|| {
            Command::new("sha256sum")
                .arg(path)
                .output()
                .ok()
                .filter(|output| output.status.success())
        })
        .ok_or_else(|| format!("cannot hash {}", path.display()))?;
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| format!("hash output is empty for {}", path.display()))
}

pub(super) fn now_ns() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}
