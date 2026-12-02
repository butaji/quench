//! The record scan of `derive_lane_view`: one record per instruction, with its handler and operand.
use super::*;

/// What the record scan leaves: one entry per instruction, in PC order.
#[cfg(feature = "jit")]
pub(super) struct Scanned {
    pub(super) records: Vec<LaneInstruction>,
    /// Per instruction: the general path executes it, and its record reads
    /// the accumulator.
    pub(super) exits: Vec<bool>,  // AUDIT(TOD-2539 #14) open work order (do it, then delete this comment; never delete it unfixed): Store exits as a bitset, one bit per record, instead of Vec<bool>.
    pub(super) reads_accumulator: Vec<bool>,  // AUDIT(TOD-2539 #14) open work order (do it, then delete this comment; never delete it unfixed): Delete this field; derive reads_accumulator from accumulator_registers != NO_ACCUMULATOR instead of storing it.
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
        exits: Vec::with_capacity(count),
        reads_accumulator: Vec::with_capacity(count),
        accumulator_registers: Vec::with_capacity(count),
        produced: Vec::with_capacity(count),
    };
    let mut producer: Option<u16> = None;
    for pc in 0..count {
        scan_record(scan, pc, &mut producer, &mut out);
    }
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
    let Scan {
        decoded,
        entries,
        function,
        memory_register,
        ..
    } = scan;

    let instruction = decoded[pc];
    let op = instruction.op();
    let binds_memory = quench_runtime::staged::wasm_instance_binding(op)
        && Some(instruction.a()) == memory_register;
    let operand = operand_of(scan, pc, instruction, binds_memory);
    // Control reaches this record only from the previous one when nothing enters it
    // (`entered_records`); the general loop never enters at a record that reads the
    // accumulator.
    let carried = producer
        .take()
        .filter(|_| ACCUMULATOR && !entries.contains(pc));
    let acc = carried.map_or(ACC_NONE, |register| {
        accumulator_field(instruction, register)
    });
    let backward_jump = backward_jump_of(decoded, pc, instruction, op);
    let selected = selected_handler(
        scan,
        pc,
        instruction,
        op,
        binds_memory,
        operand.is_some(),
        acc,
        backward_jump,
    );
    *producer = selected
        .filter(|selected| selected.produces)
        .map(|_| instruction.a());
    out.produced.push(*producer);
    out.exits.push(selected.is_none());
    out.reads_accumulator
        .push(selected.is_some() && acc != ACC_NONE);
    out.accumulator_registers.push(
        carried
            .filter(|_| selected.is_some() && acc != ACC_NONE)
            .unwrap_or(NO_ACCUMULATOR),
    );
    let handler = selected.map_or(exit_lane as Handler, |selected| selected.handler) as *const ();
    out.records.push(instruction_record(
        instruction,
        op,
        operand,
        handler,
        function,
    ));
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

/// The handler a record runs, from its operand and carried accumulator, or none where the general path
/// runs it (`scan_record`).
#[cfg(feature = "jit")]
fn selected_handler(
    scan: Scan<'_, '_>,
    pc: usize,
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    binds_memory: bool,
    has_operand: bool,
    acc: u8,
    backward_jump: bool,
) -> Option<LaneHandler> {
    let selected = if binds_memory || has_operand {
        selected_group_1(Selection {
            scan,
            binds_memory,
            pc,
            instruction,
            op,
            acc,
            backward_jump,
        })
    } else {
        None
    };
    // A generated row reads its record's `a` as its result register (`LaneFields::wide`);
    // a record whose `a` carries result flags (a numeric local target) runs the general
    // step, which decodes them, so no row tests for them.
    let row = handler_in_lane(backward_jump, acc, op as usize);
    selected.map(|chosen| adjusted_selection(instruction, op, acc, row, chosen))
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

/// The record's selected handler, adjusted for its result register or property (`scan_record`).
#[cfg(feature = "jit")]
fn adjusted_selection(
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    acc: u8,
    row: Option<LaneHandler>,
    chosen: LaneHandler,
) -> LaneHandler {
    let flagged = admits_row(op)
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && instruction.a() & !quench_runtime::bytecode::REGISTER_MASK != 0;
    // A row reads `a` as a register, so it cannot carry a numeric local target's flags:
    // such a record steps, whichever row its opcode and accumulator chose (a specialised
    // one included), but a Number row whose only flag is a numeric local target moves its
    // result to the slot itself. A return alone is no such flag: the handlers chosen for
    // it (`returning_kind`, the call rows, a returning field site) read it, and a plain
    // row's record with it steps (`generic`), so a call or `return x | 0` stays in the lane.
    let property = (quench_runtime::staged::reads_named_field(op) || admits_row(op))
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && instruction.a()
            & !(quench_runtime::bytecode::REGISTER_MASK
                | quench_runtime::bytecode::RETURN_REGISTER)
            != 0;
    let generic =
        flagged && row.is_some_and(|row| row.handler as *const () == chosen.handler as *const ());
    if let Some(handler) = generic
        .then(|| local_result_row(instruction, acc))
        .flatten()
    {
        LaneHandler { handler, ..chosen }
    } else if property || generic {
        LaneHandler {
            handler: general_step_in_lane,
            ..chosen
        }
    } else {
        chosen
    }
}

/// The inputs of one record's handler selection (`selected_group_1..6`).
#[cfg(feature = "jit")]
#[derive(Clone, Copy)]
struct Selection<'a, 'live> {
    scan: Scan<'a, 'live>,
    binds_memory: bool,
    pc: usize,
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    acc: u8,
    backward_jump: bool,
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_1(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Selection {
        binds_memory,
        instruction,
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    if binds_memory {
        Some(LaneHandler {
            handler: lane_instance_binding_memory as Handler,
            produces: false,
        })
    } else if quench_runtime::staged::wasm_f64_unary(op)
        && F64UnaryOperator::from_tag(instruction.imm()) == Some(F64UnaryOperator::SquareRoot)
    {
        handler_in_lane(backward_jump, acc, op as usize).and_then(|_| {
            LaneHandler::producer(match acc {
                ACC_NONE => protocol_row!(
                    { quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16 },
                    ACC_NONE,
                    { protocol_family::LOOP | protocol_misses::loops::F64_SQRT_NONE as u16 }
                ) as Handler,
                ACC_A => protocol_row!(
                    { quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16 },
                    ACC_A,
                    { protocol_family::LOOP | protocol_misses::loops::F64_SQRT_A as u16 }
                ) as Handler,
                ACC_B => protocol_row!(
                    { quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16 },
                    ACC_B,
                    { protocol_family::LOOP | protocol_misses::loops::F64_SQRT_B as u16 }
                ) as Handler,
                ACC_C => protocol_row!(
                    { quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16 },
                    ACC_C,
                    { protocol_family::LOOP | protocol_misses::loops::F64_SQRT_C as u16 }
                ) as Handler,
                _ => protocol_row!(
                    { quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16 },
                    ACC_PAIR,
                    { protocol_family::LOOP | protocol_misses::loops::F64_SQRT_PAIR as u16 }
                ) as Handler,
            })
        })
    } else {
        selected_group_2(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_2(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Scan {
        function,
        decoded,
        kept_arguments,
        ..
    } = sel.scan;
    let Selection {
        pc,
        instruction,
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    if admits_row(op)
        && op.reads_arguments()
        && function.arguments_slot == u16::try_from(instruction.local_slot()).ok()
        && kept_arguments
            .get_or_init(|| function.kept_arguments())
            .is_some()
    {
        // The count of the function's kept arguments: its row with that fact (`row_near`).
        let row = handler_in_lane(backward_jump, acc, op as usize);
        row.map(|row| LaneHandler {
            handler: row_near::<ARGUMENTS_COUNT>(row.handler as *const ()).unwrap_or(row.handler),
            ..row
        })
    } else if quench_runtime::staged::local_read_family(op)
        && function.arguments_slot == u16::try_from(instruction.local_slot()).ok()
        && let Some(kept) = *kept_arguments.get_or_init(|| function.kept_arguments())
    {
        // The binding a keeping activation may leave unmaterialized: its local read's row answers it
        // (`Frame::arguments_binding`). The object is made where no forwarding call follows the read
        // and the activation keeps its values to its last read (`KeptArguments::Passes`); else the marker.
        let forwards = decoded.get(pc + 1).is_some_and(|next| {
            quench_runtime::staged::forwarded_call_family(next.op())
                && next.call_window().last() == Some(instruction.result_register())
        });
        let object = kept == quench_runtime::bytecode::KeptArguments::Passes && !forwards;
        handler_in_lane(backward_jump, acc, op as usize).and_then(|row| {
            lane_frame::kept_row(row.handler as *const (), object)
                .map(|handler| LaneHandler { handler, ..row })
        })
    } else {
        selected_group_3(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_3(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Scan { decoded, .. } = sel.scan;
    let Selection {
        pc,
        instruction,
        op,
        ..
    } = sel;
    if quench_runtime::staged::calls(op) && iteration_step_in_lane(&decoded, pc) {
        Some(LaneHandler {
            handler: match for_of_step_in_lane(&decoded, pc) {
                Some(ForOfTest::Emitted) => protocol_handler::<
                    { quench_runtime::bytecode::CALL_ROW as u16 },
                    ACC_NONE,
                    {
                        protocol_family::ITERATION
                            | protocol_misses::iteration::READS_EMITTED as u16
                    },
                >(),
                Some(ForOfTest::Threaded) => protocol_handler::<
                    { quench_runtime::bytecode::CALL_ROW as u16 },
                    ACC_NONE,
                    {
                        protocol_family::ITERATION
                            | protocol_misses::iteration::READS_THREADED as u16
                    },
                >(),
                None if binding_step_in_lane(&decoded, pc) => protocol_handler::<
                    { quench_runtime::bytecode::CALL_ROW as u16 },
                    ACC_NONE,
                    { protocol_family::ITERATION | protocol_misses::iteration::BINDING as u16 },
                >(),
                None => protocol_handler::<
                    { quench_runtime::bytecode::CALL_ROW as u16 },
                    ACC_NONE,
                    { protocol_family::ITERATION | protocol_misses::iteration::STEP as u16 },
                >(),
            },
            produces: false,
        })
    } else if spreads_rest_view(instruction) {
        Some(LaneHandler {
            handler: call_rest_miss as Handler,
            produces: false,
        })
    } else {
        selected_group_4(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_4(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Scan {
        function,
        resolves_names,
        ..
    } = sel.scan;
    let Selection {
        instruction, op, ..
    } = sel;
    if quench_runtime::staged::writes_environment_slot(op) && resolves_names {
        None
    } else if quench_runtime::staged::checked_local(op)
        && !plain_frame_local(function, instruction.local_slot())
    {
        // A slot an environment, a mapped `arguments` or the self binding holds keeps its hand
        // handler; `specialize_frame_locals` then gives it the handler of its binding facts.
        Some(LaneHandler {
            handler: lane_frame::checked_local_hand(op) as Handler,
            produces: false,
        })
    } else {
        selected_group_5(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_5(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Scan { wasm, .. } = sel.scan;
    let Selection {
        instruction, op, ..
    } = sel;
    if quench_runtime::staged::reads_named_field(op) && sinks_field_in_lane(instruction) {
        Some(LaneHandler {
            handler: generated_row!(FIELD_LEAF_READ, ACC_NONE, SINK_SITE) as Handler,
            produces: false,
        })
    } else if op.immediate_layout() == ImmediateLayout::ConstructCountAndFlags
        && ImmediateLayout::super_construct(instruction.imm())
    {
        // `super(...)`: the parent pushed in place in the frame the lane runs (`derived_frames`).
        Some(LaneHandler {
            handler: derived_frames::super_construct_in_frame as Handler,
            produces: false,
        })
    } else if let Some(kind) = returning_kind(instruction) {
        Some(LaneHandler {
            handler: returning_handler(kind),
            produces: false,
        })
    } else if let Some(handler) = wasm.then(|| wasm_lane_handler(instruction)).flatten() {
        handler
    } else {
        selected_group_6(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "jit")]
fn selected_group_6(sel: Selection<'_, '_>) -> Option<LaneHandler> {
    let Selection {
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    handler_in_lane(backward_jump, acc, op as usize)
}
