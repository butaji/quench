//! The allocating GC operations of the u-jit: `struct.new*`, `array.new*`, `array.init_*`,
//! `array.fill`, `array.copy`, `ref.i31`, the extern conversions and the descriptor operations.
//! Each is a callout that runs the interpreter's own step for the operation
//! (`Vm::wasm_gc_value_step`), over the operands converted here from the frame's Wasm bits to the
//! Values the step reads, and returns the result's Wasm bits. The tiers share the rule and its
//! checks and traps.
//!
//! No frame roots anything across these callouts. An allocation only makes a collection due, and
//! a collection runs at an interpreter safepoint; a callout runs no interpreter code, so none
//! runs before the frame's next call that can re-enter the VM, and that call roots the frame's
//! references (`wasm_roots`).
// Raw-pointer field access predates `dangerous_implicit_autorefs`; the sites are reads and
// writes of `Copy` fields of a live record, and converting them to `addr_of!` is its own
// change (TOD-1202). Nothing here is a new allow: the lint did not exist when they landed.
#![allow(dangerous_implicit_autorefs)]

use super::wasm_instance_stage::value_kind;
use super::{
    Analysis, AnalysisState, CallContext, Emitter, JsError, Kind, ProgramId, Slot, Value, Vm,
    finish_callout, refresh_wasm_gc_records,
};
use quench_emit::codegen::ir::{self, MemFlagsData};
use quench_runtime::bytecode::{Function, Op, Register, WideInstruction};
use quench_runtime::staged::frame::WASM_HEADER_WORDS;
use quench_runtime::staged::machine::{Machine, MachineStage};
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_gc::{ArrayConstruction, GcStep};
use quench_runtime::staged::wasm_gc_rules::{self as rules, BITS_SECTION, OPERAND_SECTIONS, WORD};
use quench_runtime::wasm::conversion::ScalarConversionOperator as Conversion;
use quench_runtime::wasm::gc::ArraySegmentInput;
use quench_runtime::wasm::i31::I31Operator;

/// The bits of one field of a packed instruction: its opcode and its three registers.
const FIELD_BITS: u32 = 16;
/// The packed fields an instruction's operands `b` and `c` occupy (field 0 is its opcode).
const OPERAND_B_FIELD: u32 = 2;
const OPERAND_C_FIELD: u32 = 3;
/// The bit at which a frame's meta word stores its operand count.
const META_COUNT_SHIFT: u32 = 32;
/// The mask of the operand count within a frame's meta word.
const META_COUNT_MASK: u64 = 0xff;
/// The bit at which an operand entry stores its value.
const ENTRY_VALUE_SHIFT: u32 = 16;

/// The registers of `instruction`'s register window, which a window-taking allocating step reads.
fn window_reads(instruction: WideInstruction) -> Vec<Register> {
    let window = instruction.register_window();
    (window.base.raw()..window.base.raw() + window.count)
        .map(Register::from_raw)
        .collect()
}

/// The operand registers an allocating step reads, as `Vm::wasm_gc_value_step` reads them: a
/// window's registers, a pair's, and the fixed operands. `None` for an operation that is not an
/// allocating step.
pub fn allocating_reads(instruction: WideInstruction) -> Option<Vec<Register>> {
    let step = GcStep::of(instruction.op())?;
    let (a, b, c) = (
        Register::from_raw(instruction.a()),
        Register::from_raw(instruction.b()),
        Register::from_raw(instruction.c()),
    );
    Some(match step {
        GcStep::ArrayNew {
            construction: ArrayConstruction::Repeated,
        } => vec![b, c],
        GcStep::ArrayNew {
            construction: ArrayConstruction::Default,
        }
        | GcStep::GetDescriptor
        | GcStep::I31
        | GcStep::ExternConversion => vec![b],
        GcStep::Test {
            descriptor: true, ..
        } => vec![b, c],
        GcStep::StructNew {
            default: true,
            descriptor: false,
        } => Vec::new(),
        GcStep::ArrayNew {
            construction: ArrayConstruction::Fixed,
        }
        | GcStep::StructNew { .. } => window_reads(instruction),
        GcStep::ArraySegment { init: false, .. } => (b.raw()..b.raw() + ArraySegmentInput::COUNT)
            .map(Register::from_raw)
            .collect(),
        _ => return copy_reads(step, instruction, (a, b, c)),
    })
}

/// The registers a fill, a copy or an initializing segment reads: its operands and the register pair it names.
fn copy_reads(
    step: GcStep,
    instruction: WideInstruction,
    (a, b, c): (Register, Register, Register),
) -> Option<Vec<Register>> {
    Some(match step {
        GcStep::ArrayFill => {
            let (output, _) = instruction.register_pair();
            vec![a, b, c, output]
        }
        GcStep::ArrayCopy | GcStep::ArraySegment { init: true, .. } => {
            let (output, input) = instruction.register_pair();
            vec![a, b, c, output, input]
        }
        _ => return None,
    })
}

/// The kind of the word an allocating step returns; `None` for a step that returns none. An i31
/// step's operator (its immediate) decides: `ref.i31` gives a reference, `i31.get_s` and
/// `i31.get_u` an i32 (`I31Operator::apply`).
pub fn allocating_result(instruction: WideInstruction) -> Option<Kind> {
    match GcStep::of(instruction.op()) {
        Some(GcStep::ArrayFill | GcStep::ArrayCopy | GcStep::ArraySegment { init: true, .. }) => {
            None
        }
        Some(GcStep::Test {
            cast: false,
            descriptor: true,
        }) => Some(Kind::I32),
        Some(GcStep::I31) if I31Operator::from_tag(instruction.imm()) != Some(I31Operator::New) => {
            Some(Kind::I32)
        }
        _ => Some(Kind::Reference),
    }
}

/// The instruction as one word (its opcode and registers, which fit in 16 bits each) and its
/// immediate, which the callout unpacks.
pub fn pack(instruction: WideInstruction) -> i64 {
    let fields = [
        instruction.op() as u64,
        u64::from(instruction.a()),
        u64::from(instruction.b()),
        u64::from(instruction.c()),
    ];
    fields.iter().enumerate().fold(0, |packed, (index, field)| {
        packed | (field << (index as u32 * FIELD_BITS))
    }) as i64
}

/// The instruction `pack` and the immediate name.
pub fn unpack(packed: u64, imm: u64) -> WideInstruction {
    let field = |index: u32| ((packed >> (index * FIELD_BITS)) & u64::from(u16::MAX)) as u16;
    let op = Op::from_index(usize::from(field(0))).expect("packed opcode");
    WideInstruction::new(
        op,
        field(1),
        field(OPERAND_B_FIELD),
        field(OPERAND_C_FIELD),
        imm as u32,
    )
}

/// The Value of an operand the emitted code spilled: an i32 from its low word, an i64 boxed
/// where its payload does not fit, a reference as its Value bits.
pub fn operand_value(vm: &mut Vm, kind: u64, bits: u64) -> Value {
    if kind == Kind::I32 as u64 {
        Value::integer(bits as u32 as i32)
    } else if kind == Kind::I64 as u64 {
        vm.encode_bits64(bits)
    } else {
        Value::from_bits(bits)
    }
}

/// The allocating step `packed` (with immediate `imm`) over the operand block the emitted code
/// spilled: `count` registers, their kinds and their Wasm bits, then the result word `out`. The
/// step's result, if any, is its Wasm bits: a reference's Value bits, a descriptor test's flag.
/// The operands `count` of them the emitted code spilled at `operands`: the register words, then the kind
/// words, then the bit words, each section `count` long.
///
/// # Safety
/// `operands` points at the `BITS_SECTION * count + count` words of the spilled operands.
unsafe fn spilled_values(vm: &mut Vm, operands: *const u64, count: usize) -> Vec<(Register, Value)> {
    (0..count)
        .map(|index| unsafe {
            let (register, kind, bits) = (
                *operands.add(index),
                *operands.add(count + index),
                *operands.add(BITS_SECTION * count + index),
            );
            (Register::from_raw(register as u16), operand_value(vm, kind, bits))
        })
        .collect()
}

pub(super) unsafe extern "C" fn gc_allocate(
    context: *mut CallContext,
    packed: u64,
    imm: u64,
    operands: *const u64,
    count: u64,
    out: *mut u64,
) -> i64 {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    let (program, env) = unsafe { ((*context).head.program, (*context).head.env) };
    let instruction = unpack(packed, imm);
    let count = count as usize;
    // SAFETY: the emitted code spilled `count` registers, kinds and words, then `out`.
    let vm = unsafe { &mut *(*context).head.vm.cast::<Vm>() };
    // SAFETY: as above; `operands` holds the `count` operands the emitted code spilled.
    let values = unsafe { spilled_values(vm, operands, count) };
    let allocated = allocating_bits(vm, program, env, instruction, &values);
    // SAFETY: as above; the allocation may have reserved the record range.
    refresh_wasm_gc_records(unsafe { &mut *context }, vm);
    match allocated {
        Ok(bits) => {
            // SAFETY: the emitted code gives `out` a word of its own for this call.
            unsafe { *out = bits };
            0
        }
        // SAFETY: compiled code passes the context of its call.
        Err(error) => finish_callout(unsafe { &mut *context }, Ok(Err(error))),
    }
}

/// The interpreter's step of an allocating `instruction` over `operands` (each register's Value),
/// as the Wasm bits of its result's kind (`allocating_result`): a reference's Value bits, an i32
/// (a descriptor test's flag, an i31 read) zero-extended, or 0 where the step has no result. Both allocation callouts (the u-jit's `gc_allocate`, the b-jit's `allocate_frame`) run it.
pub fn allocating_bits(
    vm: &mut Vm,
    program: ProgramId,
    env: Value,
    instruction: WideInstruction,
    operands: &[(Register, Value)],
) -> Result<u64, JsError> {
    let read = |_: &Vm, register: Register| {
        operands
            .iter()
            .find(|(index, _)| index.raw() == register.raw())
            .map_or(Value::UNDEFINED, |(_, value)| *value)
    };
    let result = vm.wasm_gc_value_step(program, env, instruction, read)?;
    Ok(match (result, allocating_result(instruction)) {
        (Some(value), Some(Kind::I32)) => value.as_int().unwrap_or(0) as u32 as u64,
        (Some(value), Some(_)) => value.to_bits(),
        (_, _) => 0,
    })
}

/// The allocating step of a stitched frame's row (`quench-bjit/stencils/wasm_rows_callout.rs`,
/// `gc_allocate`): the operands are the frame's words, not spilled ones. `descriptor` names each
/// operand as a word of `register | kind << 16` (the kinds are `Kind as u64`), `count` of them, and
/// `meta` holds the immediate in its low 32 bits. The frame's registers are at the frame header's
/// offset (`WASM_HEADER_WORDS`), as the stitcher places them.
///
/// # Safety
/// `context` is the live context of the row's call, `frame` the stitched frame whose registers
/// the descriptor names, `descriptor` holds `count` words, and `out` is a word the row owns.
pub unsafe extern "C" fn allocate_frame(
    context: *mut CallContext,
    packed: u64,
    meta: u64,
    frame: *const u64,
    descriptor: *const u64,
    out: *mut u64,
) -> i64 {
    // SAFETY: compiled code passes the context of its call, whose VM is suspended in it.
    let (program, env) = unsafe { ((*context).head.program, (*context).head.env) };
    let instruction = unpack(packed, meta & u64::from(u32::MAX));
    let count = ((meta >> META_COUNT_SHIFT) & META_COUNT_MASK) as usize;
    // SAFETY: as above; the VM outlives the call.
    let vm = unsafe { &mut *(*context).head.vm.cast::<Vm>() };
    let operands = unsafe { descriptor_operands(vm, frame, descriptor, count) };
    let allocated = allocating_bits(vm, program, env, instruction, &operands);
    // SAFETY: as above; the allocation may have reserved the record range.
    refresh_wasm_gc_records(unsafe { &mut *context }, vm);
    match allocated {
        Ok(bits) => {
            // SAFETY: the row gives `out` a word of its own for this call.
            unsafe { *out = bits };
            0
        }
        // SAFETY: compiled code passes the context of its call.
        Err(error) => finish_callout(unsafe { &mut *context }, Ok(Err(error))),
    }
}

/// The operands `descriptor` names, each with its register and its value read from `frame`.
///
/// # Safety
/// `descriptor` holds `count` words, and `frame` is the stitched frame whose registers they name.
unsafe fn descriptor_operands(
    vm: &mut Vm,
    frame: *const u64,
    descriptor: *const u64,
    count: usize,
) -> Vec<(Register, Value)> {
    (0..count)
        .map(|index| unsafe {
            let entry = *descriptor.add(index);
            let register = entry as u16;
            let bits = *frame.add(WASM_HEADER_WORDS + usize::from(register));
            (
                Register::from_raw(register),
                operand_value(vm, entry >> ENTRY_VALUE_SHIFT, bits),
            )
        })
        .collect()
}

impl Analysis<'_> {
    /// Checks an allocating step: each operand it reads holds a value, and its result takes the
    /// kind the step returns.
    pub fn transfer_allocating(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
    ) -> Option<()> {
        let registers = function.registers;
        for register in allocating_reads(instruction)? {
            value_kind(state.get(register, registers)?)?;
        }
        match allocating_result(instruction) {
            Some(kind) => state.set(instruction.register_a(), registers, Slot::Value(kind)),
            None => Some(()),
        }
    }
}

impl Emitter<'_, '_> {
    /// The stack slot of an operand block of `count` operands: the operand sections, then the result word.
    pub(super) fn operand_block(&mut self, count: usize) -> ir::StackSlot {
        self.body
            .core
            .builder
            .create_sized_stack_slot(ir::StackSlotData::new(
                ir::StackSlotKind::ExplicitSlot,
                ((OPERAND_SECTIONS * count + 1) * WORD) as u32,
                WORD.trailing_zeros() as u8,
            ))
    }

    /// Spill one plan directly into the callout's stack slot, including the empty payload.
    pub(super) fn spill_operands(&mut self, pc: usize) -> rules::OperandBlock<ir::Value> {
        let plan = self.plan;
        let reads = &plan.gc_reads[pc];
        let slot = self.operand_block(reads.len());
        for (index, read) in reads.iter().enumerate() {
            let words = self.operand_words(read);
            rules::spill_operand(self.machine(), slot, MemFlagsData::trusted(), (index, reads.len()), words);
        }
        rules::operand_block(self.machine(), slot, reads.len())
    }

    fn operand_words(&mut self, &(register, kind): &(Register, Kind)) -> [ir::Value; OPERAND_SECTIONS] {
        let bits = match kind {
            Kind::I32 => {
                let value = self.read(register, Kind::I32);
                self.zero_extend(value)
            }
            Kind::I64 | Kind::Reference => self.read(register, kind),
        };
        let register_word = self.constant(Width::I64, i64::from(register.raw()));
        let kind_word = self.constant(Width::I64, kind as i64);
        [register_word, kind_word, bits]
    }

    /// Lowers an allocating step as the callout `gc_allocate`, whose status propagates. Each read
    /// register is spilled with its kind (`Plan::gc_reads`), a reference or a number's Wasm bits.
    pub fn gc_allocate(&mut self, pc: usize, instruction: WideInstruction) {
        let rules::OperandBlock { address, count, out } = self.spill_operands(pc);
        let context = self.body.core.context;
        let packed = self.constant(Width::I64, pack(instruction));
        let imm = self.constant(Width::I64, i64::from(instruction.imm()));
        let target = crate::compiled::slow_paths::EngineSlowPath::GcAllocate;
        let status = rules::call_leaf(self.machine(), target, &[context, packed, imm, address, count, out]);
        self.propagate(status);
        if let Some(kind) = allocating_result(instruction) {
            let bits = rules::load_word(self.machine(), Width::I64, MemFlagsData::trusted(), out, 0);
            let value = match kind {
                Kind::I32 => self.convert(Conversion::WrapI64, bits),
                Kind::I64 | Kind::Reference => bits,
            };
            self.write(instruction.register_a(), kind, value);
        }
    }
}
