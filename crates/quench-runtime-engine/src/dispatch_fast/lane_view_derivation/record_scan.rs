//! The record scan of `derive_lane_view`: one record per instruction, with its handler and operand.
use super::*;

#[cfg(feature = "jit")]
#[path = "record_scan/selection.rs"]
mod selection;
#[cfg(feature = "jit")]
use selection::selected_handler;

/// What the record scan leaves: one entry per instruction, in PC order.
#[cfg(feature = "jit")]
pub(super) struct Scanned {
    pub(super) records: Vec<LaneInstruction>,
    /// Per instruction: the handler its record runs before any fusion.
    pub(super) selected: Vec<*const ()>,
    /// Per instruction: the general path executes it, and its record reads
    /// the accumulator.
    pub(super) exits: Vec<bool>, // AUDIT(TOD-2539 #14) open work order (do it, then delete this comment; never delete it unfixed): Store exits as a bitset, one bit per record, instead of Vec<bool>.
    pub(super) reads_accumulator: Vec<bool>, // AUDIT(TOD-2539 #14) open work order (do it, then delete this comment; never delete it unfixed): Delete this field; derive reads_accumulator from accumulator_registers != NO_ACCUMULATOR instead of storing it.
    /// Per instruction: the register whose value a record reading the accumulator reads
    /// there, `NO_ACCUMULATOR` for a record that reads none.
    pub(super) accumulator_registers: Vec<u16>,
    /// Per instruction: the register its selected record carries as the
    /// accumulator to the record after it.
    pub(super) produced: Vec<Option<u16>>,
}

/// The function-wide facts every record of one derivation reads.
#[cfg(feature = "jit")]
#[derive(Clone, Copy)]
pub(super) struct Scan<'a, 'live> {
    pub(super) function: &'a Function,
    pub(super) decoded: &'a [WideInstruction],
    pub(super) constants: &'a [Value],
    pub(super) live: &'a dyn Fn() -> Option<
        &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
    >,
    pub(super) memory_register: Option<u16>,
    pub(super) entries: &'a InstructionSet,
    pub(super) wasm: bool,
    pub(super) resolves_names: bool,
    pub(super) kept_arguments:
        &'a std::cell::OnceCell<Option<quench_runtime::bytecode::KeptArguments>>,
}

#[cfg(feature = "jit")]
/// Per-instruction records of one derivation, in PC order (the record scan).
pub(super) fn scan_records<'live>(scan: Scan<'_, 'live>) -> Scanned {
    let count = scan.function.code.len();
    let mut out = Scanned {
        records: Vec::with_capacity(count),
        selected: Vec::new(),
        exits: Vec::with_capacity(count),
        reads_accumulator: Vec::with_capacity(count),
        accumulator_registers: Vec::with_capacity(count),
        produced: Vec::with_capacity(count),
    };
    let mut producer: Option<u16> = None;
    for pc in 0..count {
        scan_record(scan, pc, &mut producer, &mut out);
    }
    out.selected = out.records.iter().map(|record| record.handler).collect();
    out
}

/// One instruction's record: its handler, operand and carried accumulator (`scan_records`).
#[cfg(feature = "jit")]
fn scan_record<'live>(
    scan: Scan<'_, 'live>,
    pc: usize,
    producer: &mut Option<u16>,
    out: &mut Scanned,
) {
    let instruction = scan.decoded[pc];
    let op = instruction.op();
    let binds_memory = quench_runtime::staged::wasm_instance_binding(op)
        && Some(instruction.a()) == scan.memory_register;
    let operand = operand_of(scan, pc, instruction, binds_memory);
    let carried = carried_accumulator(producer, scan.entries, pc);
    let acc = carried.map_or(ACC_NONE, |register| {
        accumulator_field(instruction, register)
    });
    let backward_jump = backward_jump_of(scan.decoded, pc, instruction, op);
    let has_operand = operand.is_some();
    let selected = selected_handler(
        scan,
        pc,
        instruction,
        op,
        binds_memory,
        has_operand,
        acc,
        backward_jump,
    );
    *producer = selected
        .filter(|selected| selected.produces)
        .map(|_| instruction.a());
    let reads = selected.is_some() && acc != ACC_NONE;
    out.produced.push(*producer);
    out.exits.push(selected.is_none());
    out.reads_accumulator.push(reads);
    out.accumulator_registers
        .push(carried.filter(|_| reads).unwrap_or(NO_ACCUMULATOR));
    let handler = selected.map_or(exit_lane as Handler, |selected| selected.handler) as *const ();
    out.records.push(instruction_record(
        instruction,
        op,
        operand,
        handler,
        scan.function,
    ));
}

/// The accumulator the record at `pc` carries from its producer. Control reaches the record only from the
/// previous one when nothing enters it (`entered_records`); the general loop never enters at a record that
/// reads the accumulator.
#[cfg(feature = "jit")]
fn carried_accumulator(
    producer: &mut Option<u16>,
    entries: &InstructionSet,
    pc: usize,
) -> Option<u16> {
    producer
        .take()
        .filter(|_| ACCUMULATOR && !entries.contains(pc))
}

/// The lane record of an instruction: its handler and operand, and the `c` it carries, which a kept
/// argument read takes from its function's register count (`ARGUMENT_GET_ROW`) (`scan_record`).
#[cfg(feature = "jit")]
fn instruction_record(
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    operand: Option<LaneOperand>,
    handler: *const (),
    function: &Function,
) -> LaneInstruction {
    LaneInstruction {
        handler,
        operand: operand.unwrap_or(LaneOperand { imm: 0 }),
        a: instruction.a(),
        b: instruction.b(),
        // A kept argument read finds the values after the function's registers, whose
        // count its unused field carries (`ARGUMENT_GET_ROW`).
        c: if op as u16 == quench_runtime::staged::ARGUMENT_GET_ROW {
            function.registers as u16
        } else {
            instruction.c()
        },
        call_link: std::cell::Cell::new(NO_CALL_LINK),
        mode: 0,
    }
}

/// The operand a record reads: its binding, field and call facts (`scan_record`).
#[cfg(feature = "jit")]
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
        Some(instruction.b()) == memory_register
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
        .map(|operand| call_awaited_marked_in_lane(operand, &decoded, pc, live))
}

/// Whether the record's jump, or one of a table's entries, goes back (`scan_record`).
#[cfg(feature = "jit")]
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
        op.immediate_role() == ImmediateRole::JumpTarget && instruction.imm() as usize <= pc
    }
}
