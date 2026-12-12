//! A residual image: a program the Typed-Jones gate (`jones`) accepts, compiled as its typed
//! residual instead of on the engine. Each register's kind is solved over the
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
mod folded;
mod frame_objects;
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
/// The input row's UTF-8 decoder, which the support object links (`replay_support/utf8.rs`).
#[path = "replay_support/utf8.rs"]
mod utf8;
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
/// Lua's `setmetatable` of a table at its birth: its `__index` table is its class's prototype.
mod metatables;
mod object_emit;
mod offset_key;
#[path = "residual/ops.rs"]
mod ops;
mod overwritten;
/// Access-path identity of field reads: the holder a bound keeps across reads of one path.
mod param_escape;
mod paths;
mod present;
mod preserving;
#[path = "residual/print.rs"]
mod print;
mod reals;
mod refine;
mod regexp;
mod regions;
mod register_emit;
mod reuse;
/// A register's kind as the product stage's facts half reads it.
mod kind_slots;
mod splice;
mod split_fold;
mod states;
mod stdin_lines;
mod stored_first;
mod string_slices;
mod text_units;
mod threading;
mod trails;
mod types;
mod union;
mod union_emit;
mod unread;
mod unroll;
mod value_tests;

use serde_json::{Value, json};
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
            report["residual"] =
                json!({"status": "image", "instructions": instructions(&provenance)});
            report["engine_linked"] = json!(false);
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
    json!({"row": provenance.row, "folded": provenance.folded})
}

/// The residual object of a program with its provenance, or why the residual declines (`program_object`).
/// A program's script `entry` is the path it sees as `process.argv[1]`; `stdin_alone` is whether
/// standard input is the sole pending source a program that reads standard input's lines waits on.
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

/// The residual object of `entry` for `host`, lowered for `target`.
fn object_for(
    entry: &Path,
    target: &quench_runtime::vm::jit_backend::NativeTarget,
    host: kinds::Host,
) -> Built {
    let path = std::fs::canonicalize(entry).map_err(|error| error.to_string())?;
    kinds::lowered(
        || specialized(entry),
        host,
        |program, analysis| lower::object(program, analysis, &path.display().to_string(), target),
    )
}

/// The atoms of the names the program reads that the residual does not hold (`ops::Realm::name`) and no binding holds:
/// the engine's realm, asked once at this edge, proves which. Only the Node realm is asked (`ops::Realm`).
fn unbound_atoms(program: &quench_runtime::ResidualProgram) -> Vec<u32> {
    let realm = ops::Realm::of(program);
    if realm == ops::Realm::Lua {
        return Vec::new();
    }
    let mut read: Vec<u32> = (0..program.function_count())
        .flat_map(|index| program.function(index).instructions().collect::<Vec<_>>())
        .filter(|instruction| instruction.op().loads_name())
        .map(|instruction| instruction.atom_index())
        .filter(|atom| {
            program
                .atoms
                .get(*atom as usize)
                .is_some_and(|name| realm.name(name).is_none())
        })
        .collect();
    read.sort_unstable();
    read.dedup();
    let names: Vec<&str> = read
        .iter()
        .filter_map(|atom| program.atoms.get(*atom as usize))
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

/// The program of the script `entry`: a Lua chunk as its front-end compiles it (the projection reads the same
/// program the Lua interpreter runs), an ES module as one, any other wrapped as a CommonJS module is
/// (`kinds::module_body`), its goal the one the host loader gives it (`commonjs::source_kind`).
fn specialized(entry: &Path) -> Result<quench_runtime::ResidualProgram, String> {
    let source =
        std::fs::read_to_string(entry).map_err(|error| format!("{}: {error}", entry.display()))?;
    if entry.extension() == Some(quench_lua::SOURCE_EXTENSION.as_ref()) {
        let name = quench_lua::file_chunk_name(&entry.display().to_string());
        return quench_lua::compiler::compile_chunk(source.as_bytes(), &name);
    }
    let module =
        crate::host::shared_vm::commonjs::source_kind(entry)? == quench_runtime::SourceKind::Module;
    specialized_source(&source, &entry.display().to_string(), module)
}

/// The dynamic code one of `files` runs (`ResidualProgram::dynamic_code`), with the file that runs it. `None` where
/// none runs any, or a file does not compile as the residual reads it.
pub(super) fn dynamic_code<'p>(files: impl IntoIterator<Item = &'p Path>) -> Option<String> {
    files.into_iter().find_map(|file| {
        let construct = specialized(file).ok()?.dynamic_code()?;
        Some(format!("{construct} in {}", file.display()))
    })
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
