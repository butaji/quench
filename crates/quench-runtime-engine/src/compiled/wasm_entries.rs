//! Wasm entries: the native-entry ABI, stitched entries and the compiled target of an indirect call.

use super::*;
use quench_runtime::bitset::BitSet;

/// The native-entry ABI of compiled Wasm functions: (context, memory base or locals, memory
/// length or local count, arguments or registers, result word) -> status.
pub(crate) fn native_entry_signature(
    pointer: ir::Type,
    call_conv: cranelift_codegen::isa::CallConv,
) -> Signature {
    call_signature::typed_signature(
        call_conv,
        &[pointer, types::I64, types::I64, pointer, pointer],
        &[types::I32],
    )
}

pub(super) enum CompiledArgs<'a> {
    Values(&'a [Value]),
    RegisterWindow {
        caller: usize,
        base: usize,
        count: usize,
    },
}

/// Function `index`'s entry stitched from the b-jit's rows, under `--b-jit` where it has rows
/// for every instruction: the `WasmEntry` ABI the compiled entry has. Its World is the shared one
/// (`Analysis::with_world`), naming this process's cells and callouts.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub(super) fn stitched_entry(
    analysis: &Analysis<'_>,
    index: usize,
    (plans, cells, callable): (&[Option<Plan>], &[std::cell::Cell<usize>], &BitSet),
    memory_slot: Option<u32>,
    (full_plan, sites): (&Plan, &[(usize, usize)]),
) -> Option<Vec<u8>> {
    let (vm, program, env) = (analysis.vm, analysis.program, analysis.env);
    // The indirect call row calls the non-diagnostic reference callout.
    if !crate::compiled::admission::wasm_stencils_only()
        || vm.program_state.programs.js_jit_diagnostics_enabled()
    {
        return None;
    }
    // The program's image may hold the rows already (`wasm_image::linked`).
    if let Some(rows) = wasm_image::linked(analysis, index, memory_slot, (cells, callable)) {
        return Some(rows);
    }
    let function = analysis.code.function_get(index)?;
    let callee = |callee: usize| callee_target(callable, cells, callee);
    let canonical = |index: u32| canonical_word(vm, program, index);
    let indirect = |pc: usize| wasm_stitch::indirect::site(full_plan, sites, &canonical, pc);
    let naming = wasm_world::Naming {
        constant: &|_| true,
        callee: &callee,
        indirect: &indirect,
        memory_stable: memory_base_stable(vm, env, memory_slot),
        callouts: wasm_world::Callouts::live(),
    };
    let returns = plans[index].as_ref()?.result.is_some();
    analysis.with_world(function, full_plan, memory_slot, naming, |world| {
        wasm_stitch::stitch(function, usize::from(function.params), returns, world)
    })
}

/// The cell a callee's direct call targets while it is `callable` (it has a plan and its stitch
/// succeeded): the cell holds the entry once placed. A callee that is not callable is called
/// through the VM (`CALL_VM`), so its callers stitch all the same.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn callee_target(
    callable: &BitSet,
    cells: &[std::cell::Cell<usize>],
    callee: usize,
) -> Option<u64> {
    callable
        .contains(callee)
        .then(|| cells[callee].as_ptr() as u64)
}

/// The canonical type word of type `index` of `program`, which indirect sites compare.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn canonical_word(vm: &Vm, program: ProgramId, index: u32) -> Option<u64> {
    vm.program_state
        .programs
        .wasm_signatures(program)?
        .type_canonical(index)
        .map(|canonical| canonical.word())
}

/// Whether a growth leaves the base of the memory in `memory_slot` in place: only a reserved
/// (guarded) memory does.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn memory_base_stable(vm: &Vm, env: Value, memory_slot: Option<u32>) -> bool {
    memory_slot.is_none_or(|slot| {
        vm.heap_reads()
            .environment_slot(env, slot as usize)
            .and_then(|binding| guarded_memory(vm, binding))
            .is_some()
    })
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
pub(super) fn stitched_entry(
    _: &Analysis<'_>,
    _: usize,
    _: (&[Option<Plan>], &[std::cell::Cell<usize>], &BitSet),
    _: Option<u32>,
    _: (&Plan, &[(usize, usize)]),
) -> Option<Vec<u8>> {
    None
}

/// The `CompiledProgram::positions` entry of a function an artifact does not hold.
pub(super) const NOT_COMPILED: u32 = u32::MAX;

type DirectReferenceEntry = (
    Rc<CompiledProgram>,
    usize,
    WasmEntry,
    (u64, u64),
    *const InstanceContext,
);

/// Build the per-invocation activation for a same-instance compiled indirect
/// target. Even a monomorphic cache hit comes through here so memory, guards,
/// and mutable global addresses always reflect the current instance state.
pub(super) fn direct_reference_entry(
    vm: &mut Vm,
    compiled: Rc<CompiledProgram>,
    function: usize,
    (env, program): (Value, ProgramId),
    context_memory: Value,
    signature: Option<(
        &[quench_runtime::WasmType],
        Option<quench_runtime::WasmType>,
    )>,
) -> Option<DirectReferenceEntry> {
    let native = compiled.function(function)?;
    if signature.is_some_and(|(params, result)| {
        native.params.as_slice() != params || native.result != result
    }) {
        return None;
    }
    let entry = native.entry;
    if let Some(slot) = compiled.memory_slot
        && vm.heap_reads().environment_slot(env, slot as usize)? != context_memory
    {
        return None;
    }
    let (record, memory) = vm.publish_wasm_instance(&compiled, env, program)?;
    Some((compiled, function, entry, memory, record))
}

/// Pick a compiled artifact for an indirect target, preferring the artifact
/// that is already executing when it contains the target. This is the case
/// after profile-guided selective promotion closes over a hot indirect callee.
pub(super) fn compiled_reference_target(
    vm: &Vm,
    program: ProgramId,
    function: usize,
    caller: *const CompiledProgram,
) -> Option<Rc<CompiledProgram>> {
    let current_artifact = if caller.is_null() {
        None
    } else {
        vm.program_state
            .programs
            .compiled(program)
            .flatten()
            .filter(|compiled| std::ptr::eq(Rc::as_ptr(compiled), caller))
            .filter(|compiled| compiled.has_function(function))
            .or_else(|| {
                u32::try_from(function).ok().and_then(|function| {
                    vm.program_state.programs.wasm_tier_for_artifact_containing(
                        program,
                        function as usize,
                        caller,
                    )
                })
            })
    };
    current_artifact
        .or_else(|| {
            vm.program_state
                .programs
                .compiled(program)
                .flatten()
                .filter(|compiled| compiled.has_function(function))
        })
        .or_else(|| {
            u32::try_from(function).ok().and_then(|function| {
                vm.program_state
                    .programs
                    .wasm_tier_containing(program, function)
            })
        })
}
