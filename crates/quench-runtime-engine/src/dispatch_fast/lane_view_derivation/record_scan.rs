//! The record scan of `derive_lane_view`: one record per instruction, with its handler and operand.
use super::*;
use quench_runtime::bitset::BitSet;
use quench_stack::lazy::{Block, Lazy};
use std::convert::Infallible;

#[cfg(feature = "lane")]
#[path = "record_scan/selection.rs"]
mod selection;
#[cfg(feature = "lane")]
use selection::selected_handler;

/// What the record scan leaves: one entry per instruction, in PC order.
#[cfg(feature = "lane")]
pub(super) struct Scanned {
    pub(super) records: Vec<RecordDraft>,
    /// Per instruction: the row its record runs before any fusion.
    pub(super) selected: Vec<LaneRow>,
    /// Per instruction: the general path executes it, and its record reads
    /// the accumulator.
    pub(super) exits: BitSet,
    /// Per instruction: the register whose value a record reading the accumulator reads
    /// there, `NO_ACCUMULATOR` for a record that reads none; a record reads the accumulator
    /// exactly when this is not `NO_ACCUMULATOR`.
    pub(super) accumulator_registers: Vec<u16>,
    /// Per instruction: the register its selected record carries as the
    /// accumulator to the record after it.
    pub(super) produced: Vec<Option<u16>>,
}

/// The function's kept `arguments` binding (`Function::kept_arguments`), derived on the first local read that asks.
#[cfg(feature = "lane")]
pub(super) struct FunctionKeptArguments;

#[cfg(feature = "lane")]
impl Block for FunctionKeptArguments {
    type Source = ();
    type Ready = Option<quench_runtime::bytecode::KeptArguments>;
    type Ctx<'c> = &'c Function;
    type Error = Infallible;

    fn materialize((): &(), function: &Function) -> Result<Self::Ready, Infallible> {
        Ok(function.kept_arguments())
    }
}

/// The function-wide facts every record of one derivation reads.
#[cfg(feature = "lane")]
#[derive(Clone, Copy)]
pub(super) struct Scan<'a, 'live> {
    pub(super) function: &'a Function,
    pub(super) decoded: &'a [WideInstruction],
    pub(super) constants: &'a [Value],
    pub(super) live: &'a dyn Fn() -> Option<
        &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
    >,
    pub(super) memory_register: Option<quench_runtime::bytecode::Register>,
    pub(super) entries: &'a InstructionSet,
    pub(super) wasm: bool,
    pub(super) resolves_names: bool,
    pub(super) typed: bool,
    pub(super) kept_arguments: &'a Lazy<FunctionKeptArguments>,
}

#[cfg(feature = "lane")]
/// Per-instruction records of one derivation, in PC order (the record scan).
pub(super) fn scan_records<'live>(scan: Scan<'_, 'live>) -> Scanned {
    let count = scan.function.code.len();
    let mut out = Scanned {
        records: Vec::with_capacity(count),
        selected: Vec::new(),
        exits: BitSet::new(count),
        accumulator_registers: Vec::with_capacity(count),
        produced: Vec::with_capacity(count),
    };
    let mut producer: Option<u16> = None;
    for pc in 0..count {
        scan_record(scan, pc, &mut producer, &mut out);
    }
    out.selected = out.records.iter().map(RecordDraft::row).collect();
    out
}

/// Whether the instruction binds the memory register: a wasm instance binding into it.
#[cfg(feature = "lane")]
fn binds_memory(scan: Scan<'_, '_>, instruction: WideInstruction) -> bool {
    quench_runtime::staged::wasm_instance_binding(instruction.op())
        && Some(quench_runtime::bytecode::Register::from_raw(instruction.a())) == scan.memory_register
}

/// One instruction's record: its handler, operand and carried accumulator (`scan_records`).
#[cfg(feature = "lane")]
fn scan_record<'live>(
    scan: Scan<'_, 'live>,
    pc: usize,
    producer: &mut Option<u16>,
    out: &mut Scanned,
) {
    let instruction = scan.decoded[pc];
    let op = instruction.op();
    let binds_memory = binds_memory(scan, instruction);
    let operand = operand_of(scan, pc, instruction, binds_memory);
    let carried = carried_accumulator(producer, scan.entries, pc);
    let acc = carried.map_or(ACC_NONE, |register| {
        accumulator_field(instruction, quench_runtime::bytecode::Register::from_raw(register))
    });
    let has_operand = operand.is_some();
    let selected = selected_handler(scan, pc, instruction, binds_memory, has_operand, acc);
    *producer = selected
        .filter(|selected| selected.produces)
        .map(|_| instruction.a());
    let reads = selected.is_some() && acc != ACC_NONE;
    out.produced.push(*producer);
    if selected.is_none() {
        out.exits.insert(pc);
    }
    out.accumulator_registers
        .push(carried.filter(|_| reads).unwrap_or(NO_ACCUMULATOR));
    let row = selected.map_or(lane_row!(exit_lane), |selected| selected.handler);
    out.records.push(instruction_record(
        instruction,
        op,
        operand,
        row,
        scan.function,
    ));
}

/// The accumulator the record at `pc` carries from its producer. Control reaches the record only from the
/// previous one when nothing enters it (`entered_records`); the general loop never enters at a record that
/// reads the accumulator.
#[cfg(feature = "lane")]
fn carried_accumulator(
    producer: &mut Option<u16>,
    entries: &InstructionSet,
    pc: usize,
) -> Option<u16> {
    producer
        .take()
        .filter(|_| ACCUMULATOR && !entries.contains(pc))
}

/// The lane record of an instruction: its row and operand, and the `c` it carries, which a kept
/// argument read takes from its function's register count (`quench_runtime::bytecode::index::ARGUMENT_GET`) (`scan_record`).
#[cfg(feature = "lane")]
fn instruction_record(
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    operand: Option<LaneOperand>,
    row: LaneRow,
    function: &Function,
) -> RecordDraft {
    // A kept argument read finds the values after the function's registers, whose
    // count its unused field carries (`quench_runtime::bytecode::index::ARGUMENT_GET`).
    let c = if op as u16 == quench_runtime::bytecode::index::ARGUMENT_GET {
        function.registers
    } else {
        instruction.c()
    };
    let draft = RecordDraft::new(
        row,
        instruction.a(),
        instruction.b(),
        c,
        operand.unwrap_or(LaneOperand { imm: 0 }),
        0,
    );
    draft.call_link.set(NO_CALL_LINK);
    draft
}

/// The operand a record reads: its binding, field and call facts (`scan_record`).
#[cfg(feature = "lane")]
fn operand_of(
    scan: Scan<'_, '_>,
    pc: usize,
    instruction: WideInstruction,
    binds_memory: bool,
) -> Option<LaneOperand> {
    let Scan {
        function,
        decoded,
        constants,
        live,
        memory_register,
        ..
    } = scan;
    let op = instruction.op();
    let memory_access =
        MemoryLoad::from_direct_op(op).is_some() || MemoryStore::from_direct_op(op).is_some();
    let keeps_view = if memory_access {
        Some(quench_runtime::bytecode::Register::from_raw(instruction.b())) == memory_register
    } else {
        binds_memory
            || memory_register.is_none_or(|register| !writes_in_lane(instruction, register))
    };
    operand_in_lane(instruction, pc, constants)
        .filter(|_| {
            keeps_view
                && fields_fit_in_lane(instruction, function)
                && call_fits_in_lane(instruction)
        })
        .map(|operand| call_result_marked_in_lane(operand, instruction, pc, live))
        .map(|operand| call_awaited_marked_in_lane(operand, decoded, pc, live))
}

/// Whether the record's jump, or one of a table's entries, goes back (`scan_record`).
#[cfg(feature = "lane")]
fn backward_jump_of(
    decoded: &[WideInstruction],
    pc: usize,
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
) -> bool {
    // A table is backward when one of its entries jumps back.
    if quench_runtime::staged::wasm_branch_table(op) {
        quench_runtime::bytecode::branch_table_entries(pc, instruction)
            .any(|entry| decoded[entry].imm() as usize <= pc)
    } else {
        instruction
            .immediate_as(ImmediateRole::JumpTarget)
            .is_some_and(|target| target as usize <= pc)
    }
}
