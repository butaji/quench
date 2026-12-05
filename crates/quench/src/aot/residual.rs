//! A residual image: a program whose build-time run read a dynamic input (`strict`), compiled
//! as its typed residual instead of on the engine. Each register's kind is solved over the
//! program (`kinds`), the program lowers to one object of Cranelift functions (`lower`, `emit`)
//! that calls the support object's edge rows where a value crosses the edge, and it links
//! with that support object alone (`strict::link_object`). A program outside the forms the
//! analysis keeps falls back to the engine image, and the report names why.
/// The growing arrays a union holds, linked into groups of one representation.
mod array_links;
mod bodies;
mod unroll;
mod capture_slots;
mod collects;
#[path = "residual/emit.rs"]
mod emit;
mod field_cache;
#[path = "residual/heap.rs"]
mod heap;
#[path = "residual/call_emit.rs"]
mod call_emit;
#[path = "residual/heap_emit.rs"]
mod heap_emit;
#[path = "residual/host.rs"]
mod host;
mod inline;
#[path = "residual/kinds.rs"]
mod kinds;
#[path = "residual/loop_access.rs"]
mod loop_access;
#[path = "residual/loop_forms.rs"]
mod loop_forms;
mod loop_copy;
mod loop_guard;
mod loop_step;
mod loop_version;
#[path = "residual/lower.rs"]
mod lower;
#[path = "residual/memory.rs"]
mod memory;
mod object_emit;
mod offset_key;
#[path = "residual/builtins.rs"]
mod builtins;
#[path = "residual/ops.rs"]
mod ops;
/// Access-path identity of field reads: the holder a bound keeps across reads of one path.
mod paths;
/// What a solve keeps per instruction: its worklist and the states its successors receive.
mod points;
mod reals;
/// The refusals a build names: the first for a run, every one for a compile.
mod refusals;
mod regions;
mod reuse;
#[path = "residual/print.rs"]
mod print;
mod register_emit;
/// A function's register values at one instruction, in chunks the instructions that agree on them share.
mod state;
mod stdin_lines;
mod trails;
mod union;
mod union_emit;

use serde_json::{json, Value};
use std::path::Path;

/// Whether this compiler's support object reads its arguments without a C library.
pub(super) const BARE: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

/// Compiles the script `entry`, whose path the program sees as `process.argv[1]`, to a
/// residual image at `output`: whether it did; `report` names why not. `stdin_alone` is the
/// build-time run's proof that it waited with standard input its sole pending source
/// (`strict::Outcome::Waits`), which a program that reads standard input's lines needs.
pub(super) fn compile(
    entry: &Path,
    output: &Path,
    work: &Path,
    stdin_alone: bool,
    report: &mut Value,
) -> Result<bool, String> {
    match program_object(entry, stdin_alone) {
        Ok((object, provenance)) => {
            super::strict::link_object(&object, output, work)?;
            report["residual"] = json!({"status": "image",
                "instructions": {"row": provenance.row, "folded": provenance.folded, "hand": provenance.hand}});
            report["engine_linked"] = json!(false);
            Ok(true)
        }
        Err(reason) => {
            if quench_runtime::trace::Channel::AotLanes.on() {
                eprintln!("QUENCH_RESIDUAL declined: {reason}");
            }
            report["residual"] = json!({"status": "engine", "reason": reason});
            Ok(false)
        }
    }
}

fn program_object(entry: &Path, stdin_alone: bool) -> Result<(Vec<u8>, emit::Provenance), String> {
    if !BARE {
        return Err("no bare support object on this target".into());
    }
    let path = std::fs::canonicalize(entry).map_err(|error| error.to_string())?;
    kinds::lowered(
        || specialized(entry),
        (stdin_alone, refusals::Census::Every),
        |program, analysis| {
            lower::object(
                program,
                analysis,
                &path.display().to_string(),
                &quench_runtime::vm::jit_backend::NativeTarget::default(),
            )
        },
    )
}

/// The names among `names` that no binding of the engine's realm holds: the edge proves it once, at the build, by
/// reading each in a fresh realm of the host the engine runs a script in, where the read raises a ReferenceError.
/// A residual program never writes a global (a global write is outside its forms), so the fact holds for its run.
/// One probe program reads `PROBE_NAMES` names and answers which raised as the bits of an int32.
fn unbound(names: &[&str]) -> Vec<String> {
    if names.is_empty() {
        return Vec::new();
    }
    let Ok(host) = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new()) else {
        return Vec::new();
    };
    let mut runtime = quench_runtime::Runtime::new(host);
    names
        .chunks(PROBE_NAMES)
        .flat_map(|chunk| {
            let raised = probe_unbound(&mut runtime, chunk);
            chunk.iter().enumerate().filter(move |(bit, _)| raised & (1 << bit) != 0).map(|(_, name)| (*name).to_owned())
        })
        .collect()
}

/// The names one probe reads: the bits of a non-negative int32.
const PROBE_NAMES: usize = 31;

/// The bits of the names of `chunk` whose read raises a ReferenceError in `runtime`'s realm. The probe is a block of
/// the script's own scope, so each read resolves as the program's top level would; it throws its answer, held in a
/// binding named apart from every name it reads.
fn probe_unbound(runtime: &mut quench_runtime::Runtime<crate::NodeHost>, chunk: &[&str]) -> u32 {
    let mut answer = String::from("raised");
    while chunk.contains(&answer.as_str()) {
        answer.push('_');
    }
    let reads: String = chunk
        .iter()
        .enumerate()
        .map(|(bit, name)| format!("try {{ {name}; }} catch (error) {{ if (error instanceof ReferenceError) {answer} |= {}; }}\n", 1u32 << bit))
        .collect();
    let probe = format!("{{ let {answer} = 0;\n{reads}throw {answer}; }}");
    quench_runtime::Engine::specialize(&probe, "unbound")
        .ok()
        .and_then(|program| runtime.execute(&program).err())
        .and_then(|thrown| thrown.thrown_value())
        .and_then(quench_runtime::Value::as_number)
        .map_or(0, |raised| raised as u32)
}

/// The program of the script `entry`: an ES module as one, any other wrapped as a CommonJS module is
/// (`kinds::module_body`), its goal the one the host loader gives it (`commonjs::source_kind`).
fn specialized(entry: &Path) -> Result<quench_runtime::ResidualProgram, String> {
    let source =
        std::fs::read_to_string(entry).map_err(|error| format!("{}: {error}", entry.display()))?;
    let module = crate::host::shared_vm::commonjs::source_kind(entry)?
        == quench_runtime::SourceKind::Module;
    specialized_source(&source, &entry.display().to_string(), module)
}

/// `source`, the text of the script `name`, specialized as an ES module where `module` says so, else as a
/// CommonJS module; as TypeScript where its extension names it.
fn specialized_source(
    source: &str,
    name: &str,
    module: bool,
) -> Result<quench_runtime::ResidualProgram, String> {
    use quench_runtime::Engine;
    let typescript = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .and_then(crate::host::shared_vm::typescript_files::TypeScriptFile::of_extension)
        .is_some();
    let wrapped = || {
        [
            crate::host::shared_vm::commonjs::WRAPPER_PREFIX,
            source,
            crate::host::shared_vm::commonjs::WRAPPER_SUFFIX,
        ]
        .concat()
    };
    let specialized = match (module, typescript) {
        (true, true) => Engine::specialize_typescript_module(source, name),
        (true, false) => Engine::specialize_module(source, name),
        (false, true) => Engine::specialize_typescript(&wrapped(), name),
        (false, false) => Engine::specialize(&wrapped(), name),
    };
    specialized.map_err(|diagnostics| {
        diagnostics
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })
}

/// Runs the script `entry` in this process as its residual program (`memory::run`): its exit
/// status, or `None` where the engine runs it.
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    memory::run(entry, arguments)
}

#[cfg(test)]
mod tests;
