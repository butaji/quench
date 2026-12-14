//! The one AOT image: a program lowered ahead of time, every function as a BaseJIT body
//! (`base`, stencils derived from the staged rows, covering every record) and, where the
//! closed-world facts make it better, a lane body (`lane_region::lower_body` on
//! `LaneHelpers::Ahead`) whose leaves continue in the base body at the same PC on the same
//! Frame (`join`). Nothing runs one record at a time through a dispatch loop.
//!
//! Every run-time address in the image is a `Symbol`, so one image has three linkers that differ
//! only in where symbols resolve: a relocatable object for the system linker (`object`, the
//! `quench compile` executable), this process's memory (`live`, eager publication and tests),
//! and a file a VM loads at start (`file`). The image replaces the call-threaded graph
//! (`native_graph::lower_body`), the per-PC semantic fallback (`ahead_entry`'s loop, `eager`'s
//! fallback table) and `native_stencil.rs`, which this image replaces.
//!
//! Facts are the program's alone (`compile::aot_facts`): whole-program call targets,
//! constructor shapes, number representations and frozen globals, each a dependency whose
//! retirement sets the image's invalidation word. Heap values and shapes the code folds are
//! symbols (`Symbol::HeapValue`, `Symbol::Shape`) the loader resolves from recipes, so no
//! address of the compiling process reaches the image.

#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
#[path = "aot_image/base.rs"]
pub mod base;
#[path = "aot_image/bound.rs"]
pub mod bound;
#[path = "aot_image/file.rs"]
pub mod file;
#[path = "aot_image/join.rs"]
pub mod join;
#[path = "aot_image/live.rs"]
pub mod live;
#[path = "aot_image/object.rs"]
pub mod object;
#[path = "aot_image/page.rs"]
mod page;
#[path = "aot_image/symbols.rs"]
pub mod symbols;

/// Every body starts at this alignment in the block or the object (`live` and `object` both align by it).
const CODE_ALIGNMENT: u64 = 16;

use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::compile::aot_facts::AotFacts;
pub use symbols::Symbol;

pub use quench_runtime::vm::engine_types::AotImage;

pub use quench_runtime::vm::engine_types::CallSite;

/// The callee word of a call record bound to no closure: the deleted marker, which no callee register
/// holds at a call, so a checked direct row refuses it before it reads anything else of the record.
pub fn unbound_callee() -> u64 {
    quench_runtime::Value::DELETED.to_bits()
}

pub use quench_runtime::vm::engine_types::AotFunction;

pub use quench_runtime::vm::engine_types::LaneImage;

/// What a lowering of the image is for: its CPU baseline and target triple
/// (`jit_backend::NativeTarget`, never the build host's CPU unless asked for by name).
pub use quench_runtime::vm::native_code::NativeTarget as ImageTarget;

/// Lowers every function of `program` under `facts` for `target`. A function whose lowering refuses runs in its
/// interpreted form (`interpreted_function`) while the others keep their compiled bodies; each such function is
/// listed in `AotImage::declined` as `(function id, refusal)`, ascending by id, and reported under `QUENCH_TRACE=js-jit`.
#[cfg(feature = "jit")]
pub fn lower(
    program: &ResidualProgram,
    facts: &AotFacts,
    target: &ImageTarget,
) -> Result<AotImage, String> {
    // Every function lowers as a VM that loads the image runs it (`lowered_function`), so the image's PCs are its.
    for index in 0..program.function_count() {
        program.lowered_function(index);
    }
    let mut symbols = symbols::SymbolTable::new(program);
    let mut sites = std::collections::BTreeMap::new();
    let mut declined = Vec::new();
    let functions = (0..program.function_count() as u32)
        .map(|id| {
            lower_function(program, facts, target, id, (&mut symbols, &mut sites)).unwrap_or_else(
                |refusal| {
                    declined.push((id, refusal.into()));
                    interpreted_function(program, id)
                },
            )
        })
        .collect();
    let mut image = assemble(program, functions, symbols.finish(), &sites)?;
    image.regexps = regexps(program);
    report_declined(&declined);
    image.declined = declined;
    Ok(image)
}

/// Prints each declined function as one line when the `js-jit` channel is on.
#[cfg(feature = "jit")]
fn report_declined(declined: &[(u32, Box<str>)]) {
    if !quench_runtime::trace::Channel::JsJit.on() {
        return;
    }
    for (function, refusal) in declined {
        eprintln!("QUENCH_DECLINED function={function} refusal={refusal}");
    }
}

/// The image of `program`: its `functions`, with what their bodies name (`symbols`), each named call
/// record resolved to the call site a base body planned (`sites`). The one assembly every lowering ends in.
fn assemble(
    program: &ResidualProgram,
    functions: Vec<AotFunction>,
    symbols: symbols::Finished,
    sites: &std::collections::BTreeMap<(u32, u32, u32), CallSite>,
) -> Result<AotImage, String> {
    let symbols::Finished {
        shapes,
        heap_values,
        atoms,
        labels,
        calls,
    } = symbols;
    let calls = calls
        .into_iter()
        .map(|site| {
            sites
                .get(&site)
                .copied()
                .ok_or("a body names a call record no base body planned")
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AotImage {
        fingerprint: crate::compiled::ahead_program_fingerprint(program),
        build_id: crate::compiled::ahead_build_id(),
        world: quench_runtime::compile::aot_facts::world(program),
        functions,
        shapes,
        heap_values,
        atoms,
        labels,
        calls,
        wasm: None,
        regexps: Vec::new(),
        declined: Vec::new(),
    })
}

/// The native searches of `program`'s RegExp literals (`AotImage::regexps`): each literal's programs, compiled as the
/// regexp tier compiles a hot one (`regexp_native::ahead_code`), which a VM that loads the image adopts at their first
/// search (`live::register_regexps`). A program whose code would name a live address has none (`Regex::ahead_plans`).
#[cfg(not(feature = "jit"))]
fn regexps(_: &ResidualProgram) -> Vec<quench_runtime::vm::engine_types::AotRegexp> {
    Vec::new()
}
#[cfg(feature = "jit")]
fn regexps(program: &ResidualProgram) -> Vec<quench_runtime::vm::engine_types::AotRegexp> {
    let mut keys = std::collections::BTreeSet::new();
    quench_runtime::vm::Vm::regexp_literal_matchers(program)
        .iter()
        .flat_map(|matcher| matcher.ahead_plans())
        .filter(|(key, _)| keys.insert(key.clone()))
        .filter_map(|(key, plan)| {
            crate::regexp_native::ahead_code(&plan).map(|code| {
                quench_runtime::vm::engine_types::AotRegexp {
                    key,
                    code: code.into(),
                }
            })
        })
        .collect()
}

/// The image of Wasm program `id`, every function planned from the module's binding types `bindings`: each
/// function's stitched rows (`compiled::wasm_image`, `AotImage::wasm`), which the instance's Wasm tier links
/// in place of stitching (`compiled::wasm_image::linked`); its base body is empty, every record generic.
pub fn lower_wasm(
    vm: &quench_runtime::vm::Vm,
    id: quench_runtime::vm::ProgramId,
    program: &ResidualProgram,
    bindings: &[quench_runtime::WasmBindingType],
) -> Result<AotImage, String> {
    let mut symbols = symbols::SymbolTable::new(program);
    let wasm = wasm_rows(vm, id, program, bindings, &mut symbols);
    let functions = interpreted_functions(program);
    let mut image = assemble(
        program,
        functions,
        symbols.finish(),
        &std::collections::BTreeMap::new(),
    )?;
    image.wasm = wasm;
    Ok(image)
}

/// The Wasm rows of program `id`: each function's stitched rows, with the symbols they name interned into
/// `symbols`. None where this target does not stitch Wasm.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn wasm_rows(
    vm: &quench_runtime::vm::Vm,
    id: quench_runtime::vm::ProgramId,
    program: &ResidualProgram,
    bindings: &[quench_runtime::WasmBindingType],
    symbols: &mut symbols::SymbolTable,
) -> Option<quench_runtime::vm::engine_types::WasmRows> {
    let (memory_slot, rows) = crate::compiled::wasm_image::rows(vm, id, program, bindings);
    let functions = rows
        .into_iter()
        .map(|rows| rows.map(|rows| relocatable_wasm_rows(rows, symbols)))
        .collect();
    Some(quench_runtime::vm::engine_types::WasmRows {
        memory_slot,
        functions,
    })
}

/// One function's stitched rows as relocatable code, each named symbol interned into `symbols` as an absolute
/// eight-byte relocation.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn relocatable_wasm_rows(
    rows: crate::compiled::wasm_image::WasmImageRows,
    symbols: &mut symbols::SymbolTable,
) -> quench_runtime::vm::native_code::relocatable_code::RelocatableCode {
    use quench_runtime::vm::native_code::relocatable_code::{RelocatableCode, Relocation};
    let relocations = rows
        .symbols
        .iter()
        .map(|&(offset, symbol)| {
            let (namespace, key) = symbols.intern(symbol);
            Relocation {
                offset,
                kind: quench_runtime::vm::native_code::relocatable_code::RelocKind::Abs8,
                namespace,
                key,
                addend: 0,
            }
        })
        .collect();
    RelocatableCode {
        code: rows.code.into(),
        relocations,
    }
}

/// The Wasm rows of program `id` on a target without Wasm stitching: none.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
fn wasm_rows(
    vm: &quench_runtime::vm::Vm,
    id: quench_runtime::vm::ProgramId,
    program: &ResidualProgram,
    bindings: &[quench_runtime::WasmBindingType],
    symbols: &mut symbols::SymbolTable,
) -> Option<quench_runtime::vm::engine_types::WasmRows> {
    let _ = (vm, id, program, bindings, symbols);
    None
}

/// The base bodies of program `program`'s functions, all records generic: the interpreter runs every record
/// of a function the instance's tier did not link rows for.
fn interpreted_functions(program: &ResidualProgram) -> Vec<AotFunction> {
    (0..program.function_count() as u32)
        .map(|function| interpreted_function(program, function))
        .collect()
}

/// Function `id` in its interpreted form: an all-generic base body and no lane body, so the interpreter runs it.
fn interpreted_function(program: &ResidualProgram, id: u32) -> AotFunction {
    let records = program.function(id as usize).instructions().count() as u32;
    let code = quench_runtime::vm::native_code::relocatable_code::RelocatableCode {
        code: Box::default(),
        relocations: Box::default(),
    };
    let base = base::BaseImage {
        code,
        pc_offsets: vec![base::UNENTERED_PC_OFFSET; records as usize].into(),
        generic: (0..records).collect(),
        scratch: 0,
    };
    AotFunction {
        id,
        base,
        lane: None,
    }
}

/// One function: its base body always, its lane body where it lowers native records, the
/// lane's leaves bound to the base body's PC entries; its base body's proven calls join `sites`.
#[cfg(feature = "jit")]
fn lower_function(
    program: &ResidualProgram,
    facts: &AotFacts,
    target: &ImageTarget,
    id: u32,
    (symbols, sites): (
        &mut symbols::SymbolTable,
        &mut std::collections::BTreeMap<(u32, u32, u32), CallSite>,
    ),
) -> Result<AotFunction, String> {
    let (mut base, calls) = base::lower(program, target, id, symbols)?;
    let (mut lane, lane_calls) =
        join::lower_lane(program, facts, target, id, (&base, &calls), symbols)?;
    // A linked body's absolute words become the page references Mach-O can link in text.
    crate::aot_image::page::rewrite(&mut base.code)?;
    if let Some(lane) = &mut lane {
        crate::aot_image::page::rewrite(&mut lane.code)?;
    }
    sites.extend(
        calls
            .into_iter()
            .chain(lane_calls)
            .map(|call| ((call.function, call.pc, call.callee), call)),
    );
    Ok(AotFunction { id, base, lane })
}

#[quench_macros::ext(AotImageOps1)]
impl AotImage {
    /// The records its base bodies leave at (`Step::Leave`), over all functions: what an image
    /// with no interpreter behind it cannot run, the shrink-only budget (`aot-exact-steps.txt`)
    /// the AOT gate requires to reach zero.
    pub fn generic_rows(&self) -> usize {
        self.functions
            .iter()
            .map(|function| function.base.generic_rows())
            .sum()
    }
}

/// An execution-only build carries no lowering; the compiler that builds images enables `jit`.
#[cfg(not(feature = "jit"))]
pub fn lower(
    _: &ResidualProgram,
    _: &AotFacts,
    _: &ImageTarget,
) -> Result<AotImage, String> {
    Err("ahead image lowering requires the jit feature".into())
}
