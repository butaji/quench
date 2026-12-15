//! The Typed-Jones gate: the one decision whether `quench compile` writes an executable. A program
//! is pure when its residual lowers every instruction by a staged row or a static fold (a residual
//! image). Every other program is refused, and the reason names what the compiler could not lower.
#[path = "projection/residual_report.rs"]
pub(super) mod residual_report;
use super::{DependencyGraph, GraphRequirement, closed_world, projection as residual};
use quench_runtime::NativeTarget;
use serde_json::{Value, json};
use std::{any::Any, path::Path};

/// The gate's decision: the image it accepts, or why it refuses the program.
pub(super) enum Verdict {
    Residual,
    Refused(String),
}

/// Decides whether `entry` is pure. An accepted image is staged at `staged`, a file in the build
/// directory `work` and lowered for `target`; `report` gains what the compilers found.
pub(super) fn decide(
    entry: &Path,
    staged: &Path,
    work: &Path,
    (graph, assets): (&DependencyGraph, &super::ModuleAssets),
    target: &NativeTarget,
    report: &mut Value,
) -> Result<Verdict, String> {
    if let Some(reason) = refused_before_running(graph, target) {
        return Ok(Verdict::Refused(reason));
    }
    let order = match closed_world::initialization_order(
        &entry.canonicalize().map_err(|error| error.to_string())?,
        graph,
        assets,
    ) {
        Ok(order) => order,
        Err(gap) => return Ok(Verdict::Refused(gap.to_string())),
    };
    let built = match graph.files.len() {
        1 => residual::project(entry, target, residual::ProjectionScope::Offline)?.join(),
        _ => {
            let paths: Vec<_> = order.iter().map(closed_world::FileSpec::path).collect();
            report["closed_world"] = json!({"initialization_order": paths});
            residual::project_graph(order, target, residual::ProjectionScope::Offline)?.join()
        }
    };
    residual_verdict(built, staged, work, report)
}

/// Why `decide` refuses before anything runs: a program with an unresolved requirement never executes, and a pure
/// image links the support object this compiler carries, which is its own triple's.
fn refused_before_running(graph: &DependencyGraph, target: &NativeTarget) -> Option<String> {
    if let Some(requirement) = graph.requirements.first() {
        return Some(unresolved(requirement));
    }
    (!target.on_host_triple()).then(|| {
        format!(
            "target {}: a pure image links the support object of this compiler's own triple",
            target.triple
        )
    })
}

/// The residual step of `decide`: the residual image if every opcode lowers, else the refusal.
/// A panic in the residual compiler is a refusal too, so a compiler bug never aborts the compile.
fn residual_verdict(
    built: std::thread::Result<residual::Built>,
    staged: &Path,
    work: &Path,
    report: &mut Value,
) -> Result<Verdict, String> {
    let object = match built {
        Ok(Ok(object)) => object,
        Ok(Err(refusal)) => {
            report["residual"] = json!({"status": "refused", "reason": refusal.to_string()});
            return Ok(Verdict::Refused(format!("residual declined: {refusal}")));
        }
        Err(payload) => {
            return Ok(Verdict::Refused(format!(
                "residual compiler panicked: {}",
                panic_message(payload.as_ref())
            )));
        }
    };
    super::image_link::link_object(&object, staged, work)?;
    report["residual"] = json!({"status": "image", "compiled": residual_report::of(object.residual().as_ref())});
    report["engine_linked"] = json!(false);
    report["execution_mode"] = json!("residual");
    report["support_variant"] = json!("residual");
    Ok(Verdict::Residual)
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

/// A report value's text, empty when it has none.
fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
