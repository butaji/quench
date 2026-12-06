//! JSONL checkpoint of finished fixture observations, written as they complete and restored on resume.
use quench_node_test::case_process::CaseObservation;
use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

pub(super) fn write_checkpoint_record(
    writer: &mut BufWriter<std::fs::File>,
    inventory_hash: u64,
    fixture: &PathBuf,
    observation: &Result<CaseObservation, String>,
) -> std::io::Result<()> {
    let record = serde_json::json!({
        "inventory_hash": format!("{inventory_hash:016x}"),
        "fixture": fixture,
        "observation": observation,
    });
    serde_json::to_writer(&mut *writer, &record).map_err(std::io::Error::other)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub(super) fn load_checkpoint(
    path: &str,
    inventory_hash: u64,
    entries: &[PathBuf],
) -> Result<Vec<(usize, Result<CaseObservation, String>)>, String> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    let complete_len = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let index_by_path = entries
        .iter()
        .enumerate()
        .map(|(index, path)| (path.to_string_lossy().into_owned(), index))
        .collect::<HashMap<_, _>>();
    let expected_hash = format!("{inventory_hash:016x}");
    let mut restored = HashMap::new();
    for (line_index, line) in bytes[..complete_len]
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .enumerate()
    {
        if let Some((index, observation)) =
            restore_line(line, line_index + 1, &index_by_path, &expected_hash)?
        {
            restored.insert(index, observation);
        }
    }
    Ok(restored.into_iter().collect())
}

/// Decodes one complete checkpoint line; `None` when its fixture is not part of this run.
fn restore_line(
    line: &[u8],
    line_number: usize,
    index_by_path: &HashMap<String, usize>,
    expected_hash: &str,
) -> Result<Option<(usize, Result<CaseObservation, String>)>, String> {
    let line = std::str::from_utf8(line)
        .map_err(|error| format!("checkpoint line {line_number}: {error}"))?;
    let record: serde_json::Value = serde_json::from_str(line)
        .map_err(|error| format!("checkpoint line {line_number}: {error}"))?;
    if record
        .get("inventory_hash")
        .and_then(serde_json::Value::as_str)
        != Some(expected_hash)
    {
        return Err(format!("inventory hash mismatch on line {line_number}"));
    }
    let fixture = record
        .get("fixture")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("missing fixture on line {line_number}"))?;
    let Some(&index) = index_by_path.get(fixture) else {
        return Ok(None);
    };
    let stored = record
        .get("observation")
        .cloned()
        .ok_or_else(|| format!("missing observation on line {line_number}"))?;
    let observation: Result<CaseObservation, String> = serde_json::from_value(stored)
        .map_err(|error| format!("checkpoint line {line_number}: {error}"))?;
    Ok(Some((index, observation)))
}
