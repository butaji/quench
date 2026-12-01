#[cfg(feature = "verify-replay")]
use super::*;

#[cfg(feature = "verify-replay")]
/// The bytes of a replay mismatch's text shown before and after the first difference.
const SNIPPET_BEFORE: usize = 120;
#[cfg(feature = "verify-replay")]
/// The bytes shown after the first difference.
const SNIPPET_AFTER: usize = 240;

/// Recompiles every replayable function of `program` and appends to the file named by
/// the `replay` trace channel's path one line per function whose record or table entries differ from the
/// load's, or that does not recompile, and one summary line.
#[cfg(feature = "verify-replay")]
pub(crate) fn verify(program: &crate::bytecode::ResidualProgram) {
    use std::io::Write as _;
    let Some(replay) = program.replay.as_deref() else {
        return;
    };
    let Some(path) = crate::trace::Channel::Replay.value() else {
        return;
    };
    let mut ids: Vec<u32> = replay.functions.keys().copied().collect();
    ids.sort_unstable();
    let mut lines = Vec::new();
    let (mut same, mut differ, mut failed) = (0usize, 0usize, 0usize);
    for id in ids {
        let loaded = match program.functions[id as usize].record() {
            Some(record) => format!("{record:?}"),
            None => format!("{:?}", replay.released[&id]),
        };
        match recompile(program, id) {
            Ok(recompiled) => {
                let replayed = format!("{:?}", recompiled.function);
                let entry = recompiled
                    .entries
                    .iter()
                    .find(|(_, _, replayed, loaded)| replayed != loaded);
                if replayed == loaded && entry.is_none() {
                    same += 1;
                    continue;
                }
                differ += 1;
                let at = replayed
                    .bytes()
                    .zip(loaded.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(replayed.len().min(loaded.len()));
                let window = |text: &str| {
                    let start = at.saturating_sub(SNIPPET_BEFORE);
                    text.get(start..(at + SNIPPET_AFTER).min(text.len()))
                        .unwrap_or("")
                        .to_owned()
                };
                lines.push(format!(
                    "{{\"kind\":\"replay-differs\",\"program\":{:?},\"function\":{id},\"replayed\":{:?},\"loaded\":{:?},\"entry\":{:?}}}",
                    program.source_name,
                    window(&replayed),
                    window(&loaded),
                    entry
                ));
            }
            Err(error) => {
                failed += 1;
                lines.push(format!(
                    "{{\"kind\":\"replay-failed\",\"program\":{:?},\"function\":{id},\"error\":{:?}}}",
                    program.source_name, error
                ));
            }
        }
    }
    lines.push(format!(
        "{{\"kind\":\"replay-summary\",\"program\":{:?},\"functions\":{},\"same\":{same},\"differ\":{differ},\"failed\":{failed}}}",
        program.source_name,
        program.functions.len()
    ));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all((lines.join("\n") + "\n").as_bytes());
    }
}
