#[cfg(feature = "verify-replay")]
use super::*;

#[cfg(feature = "verify-replay")]
/// The bytes of a replay mismatch's text shown before and after the first difference.
const SNIPPET_BEFORE: usize = 120;
#[cfg(feature = "verify-replay")]
/// The bytes shown after the first difference.
const SNIPPET_AFTER: usize = 240;

/// How one function's recompilation compares with its load.
#[cfg(feature = "verify-replay")]
#[derive(Clone, Copy)]
enum Verdict {
    Same,
    Differs,
    Failed,
}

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
        match verify_function(program, replay, id, &mut lines) {
            Verdict::Same => same += 1,
            Verdict::Differs => differ += 1,
            Verdict::Failed => failed += 1,
        }
    }
    lines.push(summary_line(program, same, differ, failed));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all((lines.join("\n") + "\n").as_bytes());
    }
}

/// Recompiles function `id` and appends its trace line to `lines` when it differs or fails.
#[cfg(feature = "verify-replay")]
fn verify_function(
    program: &crate::bytecode::ResidualProgram,
    replay: &ProgramReplay,
    id: u32,
    lines: &mut Vec<String>,
) -> Verdict {
    let loaded = loaded_text(program, replay, id);
    let recompiled = match recompile(program, id) {
        Ok(recompiled) => recompiled,
        Err(error) => {
            lines.push(format!(
                "{{\"kind\":\"replay-failed\",\"program\":{:?},\"function\":{id},\"error\":{:?}}}",
                program.source_name, error
            ));
            return Verdict::Failed;
        }
    };
    let replayed = format!("{:?}", recompiled.function);
    let entry = recompiled
        .entries
        .iter()
        .find(|(_, _, replayed, loaded)| replayed != loaded);
    if replayed == loaded && entry.is_none() {
        return Verdict::Same;
    }
    lines.push(differs_line(program, id, &replayed, &loaded, entry));
    Verdict::Differs
}

/// The debug text of function `id` as the load recorded it, or as it was released.
#[cfg(feature = "verify-replay")]
fn loaded_text(
    program: &crate::bytecode::ResidualProgram,
    replay: &ProgramReplay,
    id: u32,
) -> String {
    match program.functions[id as usize].record() {
        Some(record) => format!("{record:?}"),
        None => format!("{:?}", replay.released[&id]),
    }
}

/// The trace line of a function whose recompilation differs from its load, with the text around
/// the first difference and the differing table entry.
#[cfg(feature = "verify-replay")]
fn differs_line(
    program: &crate::bytecode::ResidualProgram,
    id: u32,
    replayed: &str,
    loaded: &str,
    entry: impl std::fmt::Debug,
) -> String {
    let at = first_difference(replayed, loaded);
    format!(
        "{{\"kind\":\"replay-differs\",\"program\":{:?},\"function\":{id},\"replayed\":{:?},\"loaded\":{:?},\"entry\":{:?}}}",
        program.source_name,
        snippet(replayed, at),
        snippet(loaded, at),
        entry
    )
}

#[cfg(feature = "verify-replay")]
fn first_difference(replayed: &str, loaded: &str) -> usize {
    replayed
        .bytes()
        .zip(loaded.bytes())
        .position(|(a, b)| a != b)
        .unwrap_or(replayed.len().min(loaded.len()))
}

/// The text from `SNIPPET_BEFORE` bytes before `at` to `SNIPPET_AFTER` bytes after it.
#[cfg(feature = "verify-replay")]
fn snippet(text: &str, at: usize) -> &str {
    let start = at.saturating_sub(SNIPPET_BEFORE);
    text.get(start..(at + SNIPPET_AFTER).min(text.len()))
        .unwrap_or("")
}

#[cfg(feature = "verify-replay")]
fn summary_line(
    program: &crate::bytecode::ResidualProgram,
    same: usize,
    differ: usize,
    failed: usize,
) -> String {
    format!(
        "{{\"kind\":\"replay-summary\",\"program\":{:?},\"functions\":{},\"same\":{same},\"differ\":{differ},\"failed\":{failed}}}",
        program.source_name,
        program.functions.len()
    )
}
