//! Process observations and filesystem effects of the npm AOT scenario runs.
use quench_node_test::case_process::{CaseObservation, observe_command};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command, time::Duration};

use super::{OBSERVATION_ENVIRONMENT, REMOVED_OBSERVATION_ENVIRONMENT};

pub(super) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(super) fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
        .map_err(|e| format!("{}: {e}", path.display()))
} // AUDIT(TOD-2545 #4) open work order (do it, then delete this comment; never delete it unfixed): move to one shared sha256 digest helper also used by run-npm.rs:101 and delete this copy.
pub(super) fn success(observation: &CaseObservation) -> bool {
    observation.exit_code == Some(0) && observation.signal.is_none() && !observation.timed_out
}
pub(super) fn observe(
    mut command: Command,
    directory: &Path,
    timeout: Duration,
) -> Result<CaseObservation, String> {
    command.current_dir(directory).envs(OBSERVATION_ENVIRONMENT);
    for name in REMOVED_OBSERVATION_ENVIRONMENT {
        command.env_remove(name);
    }
    observe_command(command, timeout)
}
pub(super) fn effects(directory: &Path) -> Result<Value, String> {
    fn visit(root: &Path, directory: &Path, files: &mut Vec<Value>) -> Result<(), String> {
        let mut entries = fs::read_dir(directory)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .into_owned();
            if kind.is_dir() {
                visit(root, &path, files)?;
            } else if kind.is_symlink() {
                files.push(json!({"path":relative,"symlink":fs::read_link(path).map_err(|e|e.to_string())?}));
            } else if kind.is_file() {
                let bytes = fs::read(path).map_err(|e| e.to_string())?;
                files.push(json!({"path":relative,"bytes":bytes.len(),"sha256":digest(&bytes)}));
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    visit(directory, directory, &mut files)?;
    Ok(json!(files))
}
pub(super) fn observation(observation: &CaseObservation) -> Value {
    // CaseObservation owns the byte-exact output and process/resource protocol.
    serde_json::to_value(observation).expect("process observations are serializable")
}
