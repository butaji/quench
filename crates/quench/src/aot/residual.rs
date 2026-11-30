//! A residual image: a program whose build-time run read a dynamic input (`strict`), compiled
//! as its typed residual instead of on the engine. Each register's kind is solved over the
//! program (`kinds`), the program lowers to one object of Cranelift functions (`lower`, `emit`)
//! that calls the support object's edge rows where a value crosses the edge, and it links
//! with that support object alone (`strict::link_object`). A program outside the forms the
//! analysis keeps falls back to the engine image, and the report names why.
#[path = "residual/capture_emit.rs"]
mod capture_emit;
#[path = "residual/number_emit.rs"]
mod number_emit;
#[path = "residual/emit.rs"]
mod emit;
#[path = "residual/heap.rs"]
mod heap;
#[path = "residual/heap_emit.rs"]
mod heap_emit;
mod object_emit;
mod register_emit;
mod bodies;
/// The edge rows, arguments, faults and exit of the image the cache maps: built with it.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "residual/host.rs"]
mod host;
#[path = "residual/kinds.rs"]
mod kinds;
#[path = "residual/lower.rs"]
mod lower;
/// The residual cache maps a file pinned at `IMAGE_BASE` with `MAP_FIXED_NOREPLACE`, a name this
/// target's C library keeps only where its headers do (`aot::image_dump` declares the constant
/// locally for the same reason), and the image is x86-64 code: elsewhere `run` says `None` and
/// the engine runs the program.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "residual/memory.rs"]
mod memory;
#[path = "residual/ops.rs"]
mod ops;
#[path = "residual/print.rs"]
mod print;
#[path = "residual/readline_emit.rs"]
mod readline_emit;
mod union;
mod union_emit;

use serde_json::{json, Value};
use std::path::Path;

/// Whether this target's support object (`aot::replay_support`) reads the process's arguments:
/// the bare start on Linux x86-64 and AArch64, and the C library's `_NSGetArg*` on Darwin.
/// Elsewhere the C library keeps them to `main` — which the image's entry is — so an image of a
/// program that reads them would run with none: the compile keeps the engine image.
const SUPPORT_READS_ARGUMENTS: bool = cfg!(any(
    all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")),
    target_os = "macos",
));

/// Compiles the script `entry`, whose path the program sees as `process.argv[1]`, to a
/// residual image at `output`: whether it did; `report` names why not.
pub(super) fn compile(entry: &Path, kind: quench_runtime::SourceKind, output: &Path, work: &Path, report: &mut Value) -> Result<bool, String> {
    match program_object(entry, kind) {
        Ok(object) => {
            super::strict::link_object(&object, output, work)?;
            report["residual"] = json!({"status": "image"});
            report["engine_linked"] = json!(false);
            Ok(true)
        }
        Err(reason) => {
            if quench_runtime::trace::Channel::AotLanes.on() { eprintln!("QUENCH_RESIDUAL declined: {reason}"); }
            report["residual"] = json!({"status": "engine", "reason": reason});
            Ok(false)
        }
    }
}

fn program_object(entry: &Path, kind: quench_runtime::SourceKind) -> Result<Vec<u8>, String> {
    if !SUPPORT_READS_ARGUMENTS {
        return Err("this target's support object reads no process arguments".into());
    }
    let program = specialized(entry, kind)?;
    let analysis = kinds::analyze(&program, kind)?;
    let path = std::fs::canonicalize(entry).map_err(|error| error.to_string())?;
    lower::object(&program, &analysis, &path.display().to_string(), &quench_runtime::vm::jit_backend::NativeTarget::default())
}

/// The program of `entry`: a module is specialized as the module it is, a script wrapped as a
/// CommonJS module is (`kinds::module_body`).
fn specialized(entry: &Path, kind: quench_runtime::SourceKind) -> Result<quench_runtime::ResidualProgram, String> {
    let source = std::fs::read_to_string(entry).map_err(|error| format!("{}: {error}", entry.display()))?;
    specialized_source(&source, &entry.display().to_string(), kind)
}

/// `source`, the text of `name`, specialized in the form `kind` names.
fn specialized_source(source: &str, name: &str, kind: quench_runtime::SourceKind) -> Result<quench_runtime::ResidualProgram, String> {
    let program = match kind {
        quench_runtime::SourceKind::Module => quench_runtime::Engine::specialize_module_unspecialized(source, name),
        quench_runtime::SourceKind::Script | quench_runtime::SourceKind::Eval => {
            let wrapped = [crate::host::shared_vm::commonjs::WRAPPER_PREFIX, source, crate::host::shared_vm::commonjs::WRAPPER_SUFFIX].concat();
            quench_runtime::Engine::specialize(&wrapped, name)
        }
    };
    program.map_err(|diagnostics| format!("{} diagnostics", diagnostics.len()))
}

/// Runs the script `entry` in this process as its residual program (`memory::run`, where this
/// build has the cache): its exit status, or `None` where the engine runs it.
pub(crate) fn run(entry: &Path, arguments: &[String]) -> Option<i32> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    return memory::run(entry, arguments);
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
    {
        let _ = (entry, arguments);
        None
    }
}
