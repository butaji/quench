//! The Typed-Jones gate: the one decision whether `quench compile` writes an executable. A
//! program is pure when its build-time evaluation is the whole program (a replay image), or when
//! its residual lowers every opcode without a hand lowering (a residual image). Every other
//! program is refused, and the reason names what the compiler could not lower.
use super::{residual, strict, DependencyGraph, GraphRequirement};
use quench_runtime::NativeTarget;
use serde_json::{json, Value};
use std::{any::Any, panic::AssertUnwindSafe, path::Path};

/// The gate's decision: the image it accepts, or why it refuses the program.
pub(super) enum Verdict {
    Replay,
    Residual,
    Refused(String),
}

/// Decides whether `entry` is pure. An accepted image is staged at `staged`, a file in the build
/// directory `work` and lowered for `target`; `report` gains what the compilers found.
pub(super) fn decide(
    entry: &Path,
    staged: &Path,
    work: &Path,
    graph: &DependencyGraph,
    target: &NativeTarget,
    report: &mut Value,
) -> Result<Verdict, String> {
    if let Some(reason) = refused_before_running(graph, target) {
        return Ok(Verdict::Refused(reason));
    }
    // The residual object is pure in the program: it is built on a thread of its own while the build-time evaluation
    // runs, for the verdict that sends a program to the residual (no run waits on standard input alone), and built
    // again for the one verdict that differs. A replay image leaves the thread to the process's exit.
    let speculated = (graph.files.len() == 1)
        .then(|| speculate(entry, target))
        .transpose()?;
    let stdin_alone = match strict::compile(entry, staged, work, target, report)? {
        strict::Outcome::Image => return Ok(replay(report)),
        strict::Outcome::Waits(alone) => alone,
        strict::Outcome::Dynamic => false,
    };
    let Some(speculated) = speculated else {
        return Ok(Verdict::Refused(format!(
            "{} source files: a residual image compiles one entry file",
            graph.files.len()
        )));
    };
    residual_verdict(built(entry, target, speculated, stdin_alone), staged, work, report)
}

/// Why `decide` refuses before anything runs: a program with an unresolved requirement never executes, and a pure
/// image links the support object this compiler carries, which is its own triple's.
fn refused_before_running(graph: &DependencyGraph, target: &NativeTarget) -> Option<String> {
    if let Some(requirement) = graph.requirements.first() {
        return Some(unresolved(requirement));
    }
    (!target.on_host_triple()).then(|| {
        format!("target {}: a pure image links the support object of this compiler's own triple", target.triple)
    })
}

/// The verdict of a replay image, which `report` records.
fn replay(report: &mut Value) -> Verdict {
    report["execution_mode"] = json!("replay");
    report["support_variant"] = json!("strict");
    Verdict::Replay
}

/// The residual object `decide` links: the `speculated` one, unless every run waited on standard input alone.
fn built(
    entry: &Path,
    target: &NativeTarget,
    speculated: std::thread::JoinHandle<residual::Built>,
    stdin_alone: bool,
) -> std::thread::Result<residual::Built> {
    match stdin_alone {
        false => speculated.join(),
        true => {
            std::panic::catch_unwind(AssertUnwindSafe(|| residual::program_object(entry, target, true)))
        }
    }
}

/// Builds the residual object of `entry` for a run that waits on no standard input alone, on a thread with the
/// compile's stack (`decide`).
fn speculate(
    entry: &Path,
    target: &NativeTarget,
) -> Result<std::thread::JoinHandle<residual::Built>, String> {
    let (entry, target) = (entry.to_path_buf(), target.clone());
    std::thread::Builder::new()
        .name("quench-residual".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || residual::program_object(&entry, &target, false))
        .map_err(|error| error.to_string())
}

/// The residual step of `decide`: the residual image if every opcode lowers, else the refusal.
/// A panic in the residual compiler is a refusal too, so a compiler bug never aborts the compile.
fn residual_verdict(
    built: std::thread::Result<residual::Built>,
    staged: &Path,
    work: &Path,
    report: &mut Value,
) -> Result<Verdict, String> {
    let compiled = match built {
        Ok(built) => residual::compile(built, staged, work, report)?,
        Err(payload) => {
            return Ok(Verdict::Refused(format!(
                "residual compiler panicked: {}",
                panic_message(payload.as_ref())
            )));
        }
    };
    if !compiled {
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

/// The message a panic carried, or a placeholder when it carried none as text.
fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("(no message)")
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
