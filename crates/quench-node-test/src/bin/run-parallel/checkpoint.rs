use std::collections::HashMap;
use std::io::{BufWriter, Read, Write};
use std::path::PathBuf;

pub(super) fn write_checkpoint_record(
    writer: &mut BufWriter<std::fs::File>,
    inventory_hash: u64,
    fixture: &PathBuf,
    observation: &Result<quench_node_test::case_process::CaseObservation, String>,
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
) -> Result<
    Vec<(
        usize,
        Result<quench_node_test::case_process::CaseObservation, String>,
    )>,
    String,
> {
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
        let line = std::str::from_utf8(line)
            .map_err(|error| format!("checkpoint line {}: {error}", line_index + 1))?;
        let record: serde_json::Value = serde_json::from_str(line)
            .map_err(|error| format!("checkpoint line {}: {error}", line_index + 1))?;
        if record
            .get("inventory_hash")
            .and_then(serde_json::Value::as_str)
            != Some(expected_hash.as_str())
        {
            return Err(format!(
                "inventory hash mismatch on line {}",
                line_index + 1
            ));
        }
        let fixture = record
            .get("fixture")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("missing fixture on line {}", line_index + 1))?;
        let Some(&index) = index_by_path.get(fixture) else {
            continue;
        };
        let observation: Result<quench_node_test::case_process::CaseObservation, String> =
            serde_json::from_value(
                record
                    .get("observation")
                    .cloned()
                    .ok_or_else(|| format!("missing observation on line {}", line_index + 1))?,
            )
            .map_err(|error| format!("checkpoint line {}: {error}", line_index + 1))?;
        restored.insert(index, observation);
    }
    Ok(restored.into_iter().collect())
}
