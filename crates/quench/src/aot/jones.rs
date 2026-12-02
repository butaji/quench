//! The Typed-Jones gate: the one decision whether `quench compile` writes an executable. A
//! program is pure when its build-time evaluation is the whole program (a replay image), or when
//! its residual lowers every opcode without a hand lowering (a residual image). Every other
//! program is refused, and the reason names what the compiler could not lower.
use super::{DependencyGraph, GraphRequirement, residual, strict};
use serde_json::{Value, json};
use std::path::Path;

/// The gate's decision: the image it accepts, or why it refuses the program.
pub(super) enum Verdict {
    Replay,
    Residual,
    Refused(String),
}

/// Decides whether `entry` is pure. An accepted image is staged at `staged`, a file in the build
/// directory `work`; `report` gains what the compilers found.
pub(super) fn decide(
    entry: &Path,
    staged: &Path,
    work: &Path,
    graph: &DependencyGraph,
    report: &mut Value,
) -> Result<Verdict, String> {
    // Checked before anything runs: a program with an unresolved requirement never executes.
    if let Some(requirement) = graph.requirements.first() {
        return Ok(Verdict::Refused(unresolved(requirement)));
    }
    if let strict::Outcome::Image = strict::compile(entry, staged, work, report)? {
        report["execution_mode"] = json!("replay");
        report["support_variant"] = json!("strict");
        return Ok(Verdict::Replay);
    }
    if graph.files.len() != 1 {
        return Ok(Verdict::Refused(format!(
            "{} source files: a residual image compiles one entry file",
            graph.files.len()
        )));
    }
    if !residual::compile(entry, staged, work, report)? {
        return Ok(Verdict::Refused(format!(
            "residual declined: {}",
            text(&report["residual"]["reason"])
        )));
    }
    match hand_lowerings(&report["residual"]["instructions"]["hand"]) {
        Some(hand) => Ok(Verdict::Refused(format!(
            "residual lowers opcodes by hand: {hand}"
        ))),
        None => {
            report["execution_mode"] = json!("residual");
            report["support_variant"] = json!("residual");
            Ok(Verdict::Residual)
        }
    }
}

/// The reason a requirement the compile cannot resolve refuses the program.
fn unresolved(requirement: &GraphRequirement) -> String {
    format!(
        "unresolved requirement: {}",
        text(&requirement.report()["kind"])
    )
}

/// The hand-lowered opcodes with their counts, `op:n, ...`, or `None` when there are none.
fn hand_lowerings(hand: &Value) -> Option<String> {
    let counts = hand.as_object().filter(|counts| !counts.is_empty())?;
    Some(
        counts
            .iter()
            .map(|(op, count)| format!("{op}:{}", count.as_u64().unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// A report value's text, empty when it has none.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
