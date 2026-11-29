//! The standalone closed-world residual attempt. A program the proof admits links only libc; any
//! other program returns `false` and falls through to the runtime-linked Core image.

use std::path::Path;

use quench_runtime::bytecode::ResidualProgram;
use serde_json::{Value, json};

/// Names the Core image's builtin families in the report; other variants carry none.
pub(super) fn report_builtin_families(core: bool, families: u32, report: &mut Value) {
    if core {
        report["builtin_families"] = json!(families);
    }
}

/// Why a standalone image is not tried: a Node image's entry program is the loader's empty
/// bootstrap hook, not the application, and an image of it would print nothing and exit 0.
const ENTRY_IS_NOT_THE_APPLICATION: &str = "the entry program is the Node loader's bootstrap hook, not the application";

/// Compiles `program` standalone and writes `report`, or returns `false` when the proof does not
/// hold. The caller falls back to the runtime-linked image on `false`. Only a core compile
/// (`aot::image::compile_sources`) makes the application itself the entry program; any other
/// entry is a part of the loader, which this path must not run in the application's place.
pub(super) fn compile(
    application_entry: bool,
    program: &ResidualProgram,
    output: &Path,
    report_path: Option<&Path>,
    report: &mut Value,
) -> Result<bool, String> {
    if !application_entry {
        report["standalone_residual"] = json!({"status": "declined", "reason": ENTRY_IS_NOT_THE_APPLICATION});
        return Ok(false);
    }
    let facts = quench_runtime::compile::aot_facts::analyze(program);
    let Ok(standalone) =
        quench_runtime_engine::residual::try_compile_standalone(program, &facts, output)
    else {
        return Ok(false);
    };
    report["status"] = json!("compiled");
    report["support_variant"] = json!("standalone_residual");
    report["execution_mode"] = json!("standalone");
    report["engine_linked"] = json!(false);
    report["binary_bytes"] = json!(standalone.binary_bytes);
    report["standalone_residual"] = json!({
        "binary_bytes": standalone.binary_bytes,
        "functions": standalone.functions,
        "scoped_functions": standalone.scoped_functions,
    });
    super::cli::write_report(report_path, report)?;
    Ok(true)
}
