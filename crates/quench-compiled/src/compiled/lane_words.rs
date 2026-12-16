//! The lane's frame and context words the compiled tiers read and write too: a frame's word at an index, the
//! running VM of a lane context, a capture's read and store views, a region's payload, an instance's direct
//! memory and a function's entry fill. Plain reads over the runtime's types, owned below both.
use crate::compiled_prelude::*;
use crate::compiled::lane_types::CAPTURE_STORES;
use quench_runtime::vm::engine_types::{CONSTRUCT_PLANS, ConstructPlan, LaneContext};
use crate::compiled::Function;
use quench_runtime::bytecode::{FieldLayout, ImmediateLayout, InstructionField, Op, WideInstruction};

/// The header word `index` (a `staged::frame` `CONTEXT_*`) of the window at `registers`: the words count
/// down from register 0, so `sub(index)` words below it.
///
/// # Safety
/// `registers` is a live window, with the frame's context words below it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn frame_word(registers: *const Value, index: usize) -> u64 {
    // SAFETY: as the caller promises.
    unsafe { *registers.cast::<u64>().sub(index) }
}

/// Writes the header word `index` of the window at `registers` (`frame_word`).
///
/// # Safety
/// As `frame_word`, and the caller owns the window's header.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn set_frame_word(registers: *mut Value, index: usize, word: u64) {
    // SAFETY: as the caller promises.
    unsafe { *registers.cast::<u64>().sub(index) = word }
}

/// The registers of an activation of `function` that start initialized: those below its entry
/// liveness bound. A body whose frames a collection scans whole (`RegisterMasks::too_large_to_keep`)
/// keeps every register initialized, as its masks are not kept.
pub fn entry_fill(
    code: &quench_runtime::bytecode::ResidualProgram,
    function: &Function,
) -> u16 {
    if quench_runtime::compile::liveness::RegisterMasks::too_large_to_keep(function) {
        function.registers
    } else {
        code.entry_fill(function)
    }
}

/// # Safety
/// The context outlives the lane run, and no other reference to the VM is live while a handler runs.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn vm<'a>(cx: *mut LaneContext) -> &'a mut Vm {
    unsafe { &mut *(*cx).vm }
}

/// The program store's body memo (`tier_machine::Codes`), borrowed for one transition of a lane body.
///
/// # Safety
/// As `vm`: the lane runs on its VM's thread, and no other borrow of the body memo is held while this one is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn code_memo<'a>(cx: *mut LaneContext) -> &'a mut quench_runtime::vm::tier_machine::Codes {
    unsafe { vm(cx) }.programs.codes_mut()
}

/// The slots a `LaneContext::capture` reads, its tag cleared.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn capture_reads(capture: *const usize) -> *const usize {
    capture.map_addr(|address| address & !CAPTURE_STORES)
}

/// The slots a `LaneContext::capture` tagged `CAPTURE_STORES` lets a store write.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn capture_stores(capture: *const usize) -> Option<*const usize> {
    (capture.addr() & CAPTURE_STORES != 0).then(|| capture_reads(capture))
}

/// The dense slot view of the environment a `LaneContext::capture` names (`None` where it has
/// none), and whether that capture admits direct stores (`capture_stores`).
///
/// # Safety
/// `capture` is null or names a live environment's storage, which the caller keeps live.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn capture_view(capture: *const usize) -> (Option<(*const Value, usize)>, bool) {
    // SAFETY: as the caller promises.
    (
        unsafe {
            quench_runtime::tier_surface::EnvironmentRuns::native_storage_view(capture_reads(
                capture,
            ))
        },
        capture_stores(capture).is_some(),
    )
}

/// Names `payload`, the dispatch of the native loop region that runs on the activation of the lane
/// `context`, to the helpers its rows call (`region_call_in_lane`), and returns the one it replaces:
/// a region's calls run lane code that may enter regions of its own.
///
/// # Safety
/// `context` is the running lane's.
pub unsafe fn region_payload_in_lane(context: usize, payload: usize) -> usize {
    // SAFETY: the caller's contract.
    std::mem::replace(
        unsafe { &mut (*(context as *mut LaneContext)).region_payload },
        payload,
    )
}

/// Whether the speculative kinds stood on this thread: once an update overflowed one, no later
/// view speculates (its loops would overflow again and retire again).
#[thread_local]
static SPECULATION_RETIRED: std::cell::Cell<bool> = std::cell::Cell::new(false);

/// Whether a view may speculate: none overflowed on this thread yet.
pub fn speculation_allowed() -> bool {
    !SPECULATION_RETIRED.get()
}

/// Notes that a speculative kind overflowed; returns whether it was the first time.
pub fn note_retired() -> bool {
    !SPECULATION_RETIRED.replace(true)
}

/// The staged operation the packed helper runs directly, decoded from `instruction`, where it has a direct arm.
pub fn direct_operation(
    instruction: quench_runtime::bytecode::WideInstruction,
) -> Option<quench_runtime::staged::Operation<(), ()>> {
    quench_runtime::staged::meaning::decoded(instruction).filter(|operation| operation.direct_helper())
}

/// Array literal effects shared by the lane and the packed native helper.
/// Decoding is pure. Only the running lane can allocate or write the array.
pub enum ArrayEffect {
    Make(quench_runtime::bytecode::Register, quench_runtime::staged::Allocation),
    Define {
        array: quench_runtime::bytecode::Register,
        value: quench_runtime::bytecode::Register,
        index: u32,
    },
}

impl ArrayEffect {
    pub fn decode(instruction: WideInstruction) -> Option<Self> {
        use quench_runtime::staged::Allocation;
        if instruction.result_flags() != 0 || instruction.writes_current_this() {
            return None;
        }
        if instruction.op().is_define_array_element() {
            return Some(Self::Define {
                array: instruction.register_b(),
                value: instruction.register_a(),
                index: instruction.imm(),
            });
        }
        let (result, allocation @ Allocation::Array { .. }) = Allocation::decode(instruction, &[])? else {
            return None;
        };
        Some(Self::Make(result, allocation))
    }
}

/// Whether the packed helper runs `instruction` directly, so the planner packs its step (`steps::packed_words`).
pub fn family_covers(instruction: quench_runtime::bytecode::WideInstruction) -> bool {
    direct_operation(instruction).is_some() || ArrayEffect::decode(instruction).is_some()
}

/// The construct plan cache entry `callee` owns, when it names a heap cell.
#[inline]
pub fn construct_plan_index(callee: Value) -> Option<usize> {
    callee
        .heap_index()
        .map(|index| index as usize & (CONSTRUCT_PLANS - 1))
}

/// `callee`'s construct plan while it holds: the entry names `callee`, the prototype
/// layout keeps the plan's epoch and `callee`'s own layout still yields the planned
/// `prototype`, from which the receiver's template is derived.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn holding_construct_plan(vm: &Vm, callee: Value) -> Option<ConstructPlan> {
    holding_construct_plan_index(vm, callee).map(|index| vm.lane_stack.construct_plans[index])
}

/// The construct plan cache index of `callee`'s plan while it holds (`holding_construct_plan`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn holding_construct_plan_index(vm: &Vm, callee: Value) -> Option<usize> {
    let index = construct_plan_index(callee)?;
    vm.lane_stack
        .construct_plans
        .holds(index, callee)
        .then_some(index)
}

/// The one register `registers` names, when they name exactly one.
fn single_register(mut registers: impl Iterator<Item = Register>) -> Option<Register> {
    let first = registers.next()?;
    registers.all(|register| register == first).then_some(first)
}

/// The register every compiled linear-memory access of `function` goes
/// through, when there is exactly one: the direct accesses', or in a body with none, its
/// vector accesses' (`WasmMemoryAddress`) when the prologue binds it, as lowering binds a
/// memory32 memory once per call.
pub fn memory_register(function: &Function) -> Option<Register> {
    let instructions = || function.code.iter().map(|packed| function.widened(*packed));
    let direct = instructions().filter_map(|instruction| {
        quench_runtime::staged::wasm_memory::bound_memory_register(instruction)
    });
    single_register(direct).or_else(|| {
        let vector = single_register(
            instructions()
                .filter(|instruction| quench_runtime::staged::wasm_memory_address(instruction.op()))
                .map(|instruction| Register::from_raw(instruction.c())),
        )?;
        instructions()
            .take_while(|instruction| quench_runtime::staged::wasm_setup_family(instruction.op()))
            .any(|instruction| {
                quench_runtime::staged::wasm_instance_binding(instruction.op())
                    && instruction.register_a() == vector
            })
            .then_some(vector)
    })
}

/// Whether the lane may run `instruction` from its view record: every
/// register it names lies inside the register file and carries no flag.
pub fn fields_fit_in_lane(instruction: WideInstruction, function: &Function) -> bool {
    let registers = function.registers;
    let op = instruction.op();
    let fields = [
        (InstructionField::A, instruction.a()),
        (InstructionField::B, instruction.b()),
        (InstructionField::C, instruction.c()),
    ];
    let numeric_local = instruction.writes_numeric_local()
        && instruction.a() & quench_runtime::bytecode::RETURN_REGISTER == 0
        && instruction.result_register().raw() < function.locals;
    let registers_fit = fields
        .iter()
        .all(|&(field, value)| field_fits(instruction, op, field, value, registers, numeric_local));
    let window_fits = op.field_layout(InstructionField::B) != FieldLayout::RegisterWindowBase
        || u32::from(instruction.b()) + u32::from(instruction.c()) <= u32::from(registers);
    let pair_fits = op.immediate_layout() != ImmediateLayout::RegisterPair || {
        let (first, second) = ImmediateLayout::register_pair(instruction.imm());
        first.raw() < registers && second.raw() < registers
    };
    registers_fit && window_fits && pair_fits
}

/// Whether the operand `value` of `field`, of `instruction` (`op`), names a register of a frame of
/// `registers`; a result into a numeric local (`numeric_local`) names none.
fn field_fits(
    instruction: WideInstruction,
    op: Op,
    field: InstructionField,
    value: u16,
    registers: u16,
    numeric_local: bool,
) -> bool {
    match op.field_layout(field) {
        FieldLayout::ResultRegister if field == InstructionField::A && numeric_local => true,
        FieldLayout::ResultRegister
            if field == InstructionField::A && returns_into_frame(instruction, op) =>
        {
            instruction.result_register().raw() < registers
        }
        layout => register_layout_fits(layout, value, registers),
    }
}

/// Whether the operand `value` of a field laid out as `layout` names a register of a frame of `registers`.
fn register_layout_fits(layout: FieldLayout, value: u16, registers: u16) -> bool {
    match layout {
        FieldLayout::FieldBase => field_base_fits(value, registers),
        FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister => value
            .checked_sub(quench_runtime::bytecode::OPTIONAL_REGISTER_BIAS.raw())
            .is_none_or(|register| register < registers),
        FieldLayout::Operand => operand_fits(value, registers),
        layout => !layout.is_register_field() || value < registers,
    }
}

fn field_base_fits(value: u16, registers: u16) -> bool {
    value == quench_runtime::bytecode::FieldBase::NESTED
        || quench_runtime::bytecode::FieldBase(value)
            .register_index()
            .is_none_or(|register| register.raw() < registers)
}

fn operand_fits(value: u16, registers: u16) -> bool {
    quench_runtime::bytecode::Operand(value)
        .register_index()
        .is_none_or(|register| register.raw() < registers)
}

/// Whether the result register of `instruction` (`op`) is one the frame reads back: a lane call's
/// return flag (`call_fits_in_lane`), as is the spread of a kept rest view (`call_rest_miss`),
/// whose every path completes a returning call.
fn returns_into_frame(instruction: WideInstruction, op: Op) -> bool {
    op.traits()
        .has(quench_runtime::bytecode::Traits::FRAME_RETURNABLE)
        || op
            .traits()
            .has(quench_runtime::bytecode::Traits::REST_SPREAD_CALL)
        || (quench_runtime::staged::computes_binary(op) && instruction.returns_from_frame())
}

/// The bytes of memory binding `binding` code addresses in place (`MemoryStorage::direct_view`).
pub fn direct_memory(vm: &Vm, binding: Value) -> Option<(*mut u8, usize)> {
    direct_memory_and_guard(vm, binding).map(|(bytes, _)| bytes)
}

/// `direct_memory` with the memory's guard reservation, read together.
pub fn direct_memory_and_guard(
    vm: &Vm,
    binding: Value,
) -> Option<((*mut u8, usize), Option<(*mut u8, usize)>)> {
    let Some(Cell::WasmMemory { bytes, .. }) = vm.heap_reads().get(binding) else {
        return None;
    };
    bytes.direct_view()
}
