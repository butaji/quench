//! A residual image: a program whose build-time run read a dynamic input (`strict`), compiled
//! as its typed residual instead of on the engine. Each register's kind is solved over the
//! program (`kinds`), the program lowers to one object of Cranelift functions (`lower`, `emit`)
//! that calls the support object's edge rows where a value crosses the edge, and it links
//! with that support object alone (`image_link::link_object`). A program outside the forms the
//! analysis keeps falls back to the engine image, and the report names why.
mod bodies;
mod body_compile;
#[path = "residual/builtins.rs"]
mod builtins;
#[path = "residual/call_emit.rs"]
mod call_emit;
mod callees_first;
mod capture_slots;
mod constant_copies;
mod dynamic;
mod dynamic_emit;
#[path = "residual/emit.rs"]
mod emit;
mod enumerate;
#[path = "residual/fallback.rs"]
mod fallback;
mod field_cache;
mod preserving;
mod frame_objects;
mod folded;
mod fresh_this;
mod heads;
#[path = "residual/heap.rs"]
mod heap;
#[path = "residual/heap_emit.rs"]
mod heap_emit;
/// The shared contents analysis values hold, in a per-thread arena.
mod held;
#[path = "residual/host.rs"]
mod host;
mod inline;
mod instance;
/// The ranges of `Val::Integer`: integral binary64s, both infinities among them.
mod integral;
mod iteration_regions;
#[path = "residual/kinds.rs"]
mod kinds;
#[path = "residual/loop_access.rs"]
mod loop_access;
mod loop_copy;
mod loop_counter;
#[path = "residual/loop_forms.rs"]
mod loop_forms;
mod loop_guard;
mod loop_step;
mod loop_version;
#[path = "residual/lower.rs"]
mod lower;
#[path = "residual/memory.rs"]
mod memory;
mod object_emit;
mod offset_key;
#[path = "residual/ops.rs"]
mod ops;
mod overwritten;
/// Access-path identity of field reads: the holder a bound keeps across reads of one path.
mod paths;
mod present;
#[path = "residual/print.rs"]
mod print;
mod reals;
mod refine;
mod regexp;
mod regions;
mod register_emit;
mod reuse;
mod splice;
mod stored_first;
mod split_fold;
mod states;
mod stdin_lines;
mod string_slices;
mod text_units;
mod threading;
mod trails;
mod union;
mod union_emit;
mod unread;
mod unroll;
mod value_tests;
mod types;

use serde_json::{json, Value};
use std::path::Path;

/// Whether this compiler's support object reads its arguments without a C library.
pub(super) const BARE: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

/// Links the residual object `built` to a residual image at `output`: whether it did; `report`
/// names why not.
pub(super) fn compile(
    built: Built,
    output: &Path,
    work: &Path,
    report: &mut Value,
) -> Result<bool, String> {
    match built {
        Ok((object, provenance)) => {
            super::image_link::link_object(&object, output, work)?;
            report["residual"] = json!({"status": "image", "instructions": instructions(&provenance)});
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

/// Writes the residual object an engine image runs before its engine (`engine_object`) to `path`: whether there is
/// one; `report` names what it holds, or why the engine runs alone.
pub(super) fn write_engine_object(
    entry: &Path,
    target: &quench_runtime::vm::jit_backend::NativeTarget,
    path: &Path,
    report: &mut Value,
) -> Result<bool, String> {
    match engine_object(entry, target) {
        Ok((object, provenance)) => {
            std::fs::write(path, object).map_err(|error| error.to_string())?;
            report["residual"] = json!({"status": "linked", "instructions": instructions(&provenance)});
            Ok(true)
        }
        Err(reason) => {
            report["residual"] = json!({"status": "engine", "reason": reason});
            Ok(false)
        }
    }
}

/// Where a residual object's instructions came from, as a report records it.
fn instructions(provenance: &emit::Provenance) -> Value {
    json!({"row": provenance.row, "folded": provenance.folded, "hand": provenance.hand})
}

/// The residual object of a program with its provenance, or why the residual declines (`program_object`).
/// A program's script `entry` is the path it sees as `process.argv[1]`; `stdin_alone` is the build-time run's
/// proof that it waited with standard input its sole pending source (`strict::Outcome::Waits`), which a program
/// that reads standard input's lines needs.
pub(super) type Built = Result<(Vec<u8>, emit::Provenance), String>;

pub(super) fn program_object(
    entry: &Path,
    target: &quench_runtime::vm::jit_backend::NativeTarget,
    stdin_alone: bool,
) -> Built {
    if !BARE {
        return Err("no bare support object on this target".into());
    }
    object_for(entry, target, kinds::Host::Image { stdin_alone })
}

/// The residual object of `entry` that its engine's process runs first, as `quench` runs a script (`memory::run`):
/// the same analysis, whose failed check restarts the run as the engine's. An engine image links it (`run_linked`).
pub(super) fn engine_object(entry: &Path, target: &quench_runtime::vm::jit_backend::NativeTarget) -> Built {
    object_for(entry, target, kinds::Host::Engine)
}

/// The residual object of `entry` for `host`, lowered for `target`.
fn object_for(entry: &Path, target: &quench_runtime::vm::jit_backend::NativeTarget, host: kinds::Host) -> Built {
    let path = std::fs::canonicalize(entry).map_err(|error| error.to_string())?;
    kinds::lowered(
        || specialized(entry),
        host,
        |program, analysis| {
            lower::object(
                program,
                analysis,
                &path.display().to_string(),
                target,
            )
        },
    )
}

/// The atoms of the names the program reads that the residual does not hold (`ops::host_name`) and no binding holds:
/// the engine's realm, asked once at this edge, proves which.
fn unbound_atoms(program: &quench_runtime::ResidualProgram) -> Vec<u32> {
    let mut read: Vec<u32> = (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().loads_name())
        .map(|instruction| instruction.atom_index())
        .filter(|atom| {
            program
                .atoms
                .get(*atom as usize)
                .is_some_and(|name| ops::host_name(name).is_none())
        })
        .collect();
    read.sort_unstable();
    read.dedup();
    let names: Vec<&str> = read
        .iter()
        .filter_map(|atom| program.atoms.get(*atom as usize).map(|name| name.as_ref()))
        .collect();
    let unbound = unbound(&names);
    read.iter()
        .zip(&names)
        .filter(|(_, name)| unbound.iter().any(|free| free == *name))
        .map(|(atom, _)| *atom)
        .collect()
}

/// The names among `names` that no binding of the engine's realm holds: the edge proves it once, at the build, by
/// reading each in a fresh realm of the host the engine runs a script in, where the read raises a ReferenceError.
/// A residual program never writes a global (a global write is outside its forms), so the fact holds for its run.
fn unbound(names: &[&str]) -> Vec<String> {
    if names.is_empty() {
        return Vec::new();
    }
    let Ok(host) = crate::NodeHost::new(vec!["quench".into()]).with_exec_argv(Vec::new()) else {
        return Vec::new();
    };
    let mut runtime = quench_runtime::Runtime::new(host);
    names
        .iter()
        .filter(|name| {
            let probe = format!(
                "try {{ {name}; }} catch (error) {{ if (error instanceof ReferenceError) throw 0; }}"
            );
            quench_runtime::Engine::specialize(&probe, "unbound")
                .is_ok_and(|program| runtime.execute(&program).is_err())
        })
        .map(|name| (*name).to_owned())
        .collect()
}

/// The program of the script `entry`: an ES module as one, any other wrapped as a CommonJS module is
/// (`kinds::module_body`), its goal the one the host loader gives it (`commonjs::source_kind`).
fn specialized(entry: &Path) -> Result<quench_runtime::ResidualProgram, String> {
    let source =
        std::fs::read_to_string(entry).map_err(|error| format!("{}: {error}", entry.display()))?;
    let module =
        crate::host::shared_vm::commonjs::source_kind(entry)? == quench_runtime::SourceKind::Module;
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

/// Runs the residual program an engine image links (`engine_object`), whose entry is `main`, with `arguments`
/// (`process.argv.slice(2)`): its exit status, or `None` in the engine's run after a failed check.
pub fn run_linked(main: unsafe extern "C" fn() -> i32, arguments: &[String]) -> Option<i32> {
    fallback::run_entry(main as usize, arguments)
}

#[cfg(test)]
mod tests;

/// A residual function's symbol: its index, and where symbols are kept (`QUENCH_KEEP_SYMBOLS`) its
/// JavaScript name too, so a profile or a size breakdown names the source function.
fn symbol_name(module: &lower::Module<'_>, index: u32) -> String {
    let symbol = format!("quench_residual_function_{index}");
    if !quench_runtime::vm::switches::keep_symbols() {
        return symbol;
    }
    let function = module
        .program
        .function(module.analysis.bodies.origin(index));
    let atom = function.name.or(function.inferred_name);
    match atom.and_then(|atom| module.program.atoms.get(atom as usize)) {
        Some(name) => format!("{symbol}_{name}"),
        None => symbol,
    }
}
