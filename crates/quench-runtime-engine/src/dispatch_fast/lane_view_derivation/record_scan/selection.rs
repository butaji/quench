//! The handler selection of one record: the branch groups that pick the lane handler its
//! instruction runs, from its operand and carried accumulator.
use super::*;

/// The handler a record runs, from its operand and carried accumulator, or none where the general path
/// runs it (`scan_record`).
#[cfg(feature = "lane")]
pub(super) fn selected_handler(
    scan: Scan<'_, '_>,
    pc: usize,
    instruction: WideInstruction,
    binds_memory: bool,
    has_operand: bool,
    acc: u8,
) -> Option<LaneHandler> {
    let op = instruction.op();
    let backward_jump = backward_jump_of(scan.decoded, pc, instruction, op);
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
    selected.map(|chosen| adjusted_selection(instruction, op, acc, chosen))
}

/// The handler one selection group chose for a record: the opcode's installed row as it is,
/// or a handler specialized to the record's facts.
#[cfg(feature = "lane")]
#[derive(Clone, Copy)]
enum Pick {
    Row(LaneHandler),
    Specialized(LaneHandler),
}

#[cfg(feature = "lane")]
impl Pick {
    fn lane(self) -> LaneHandler {
        match self {
            Pick::Row(handler) | Pick::Specialized(handler) => handler,
        }
    }
}

/// The record's selected handler, adjusted for its result register or property (`scan_record`).
#[cfg(feature = "lane")]
fn adjusted_selection(
    instruction: WideInstruction,
    op: quench_runtime::bytecode::Op,
    acc: u8,
    chosen: Pick,
) -> LaneHandler {
    // A row reads `a` as a register, so it cannot carry a numeric local target's flags:
    // such a record steps, whichever row its opcode and accumulator chose (a specialised
    // one included), but a Number row whose only flag is a numeric local target moves its
    // result to the slot itself. A return alone is no such flag: the handlers chosen for
    // it (`returning_kind`, the call rows, a returning field site) read it, and a plain
    // row's record with it steps (`generic`), so a call or `return x | 0` stays in the lane.
    let generic = numeric_local_target(instruction, op) && matches!(chosen, Pick::Row(_));
    let chosen = chosen.lane();
    if let Some(handler) = generic
        .then(|| local_result_row(instruction, acc))
        .flatten()
    {
        LaneHandler { handler, ..chosen }
    } else if carries_property_flags(instruction, op) || generic {
        LaneHandler {
            handler: lane_row!(general_step_in_lane),
            ..chosen
        }
    } else {
        chosen
    }
}

/// Whether a record's `a` carries a numeric local target's flags, which no row can read (`adjusted_selection`).
#[cfg(feature = "lane")]
fn numeric_local_target(instruction: WideInstruction, op: quench_runtime::bytecode::Op) -> bool {
    admits_row(op)
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && instruction.a() & !quench_runtime::bytecode::REGISTER_MASK != 0
}

/// Whether a record's `a` carries the flags of a property read or a returning row (`adjusted_selection`).
#[cfg(feature = "lane")]
fn carries_property_flags(instruction: WideInstruction, op: quench_runtime::bytecode::Op) -> bool {
    (quench_runtime::staged::reads_named_field(op) || admits_row(op))
        && matches!(
            op.field_layout(InstructionField::A),
            FieldLayout::ResultRegister
        )
        && instruction.a()
            & !(quench_runtime::bytecode::REGISTER_MASK | quench_runtime::bytecode::RETURN_REGISTER)
            != 0
}

/// The inputs of one record's handler selection (`selected_group_1..6`).
#[cfg(feature = "lane")]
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
#[cfg(feature = "lane")]
fn selected_group_1(sel: Selection<'_, '_>) -> Option<Pick> {
    let Selection {
        binds_memory,
        instruction,
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    if binds_memory {
        Some(Pick::Specialized(LaneHandler {
            handler: lane_row!(lane_instance_binding_memory),
            produces: false,
        }))
    } else if quench_runtime::staged::wasm_f64_unary(op)
        && F64UnaryOperator::from_tag(instruction.imm()) == Some(F64UnaryOperator::SquareRoot)
    {
        handler_in_lane(sel.scan.typed, backward_jump, acc, op as usize)
            .and_then(|_| LaneHandler::producer(f64_sqrt_row(acc)))
            .map(Pick::Specialized)
    } else {
        selected_group_2(sel)
    }
}

/// The row of a square root of a wasm `f64`, at the accumulator `acc` it reads (`selected_group_1`).
#[cfg(feature = "lane")]
fn f64_sqrt_row(acc: u8) -> LaneRow {
    match acc {
        ACC_NONE => lane_row!(
            protocol_row;
            quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16,
            ACC_NONE,
            protocol_family::LOOP | protocol_misses::loops::F64_SQRT_NONE as u16
        ),
        ACC_A => lane_row!(
            protocol_row;
            quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16,
            ACC_A,
            protocol_family::LOOP | protocol_misses::loops::F64_SQRT_A as u16
        ),
        ACC_B => lane_row!(
            protocol_row;
            quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16,
            ACC_B,
            protocol_family::LOOP | protocol_misses::loops::F64_SQRT_B as u16
        ),
        ACC_C => lane_row!(
            protocol_row;
            quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16,
            ACC_C,
            protocol_family::LOOP | protocol_misses::loops::F64_SQRT_C as u16
        ),
        _ => lane_row!(
            protocol_row;
            quench_runtime::bytecode::WASM_F64_UNARY_ROW as u16,
            ACC_PAIR,
            protocol_family::LOOP | protocol_misses::loops::F64_SQRT_PAIR as u16
        ),
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "lane")]
fn selected_group_2(sel: Selection<'_, '_>) -> Option<Pick> {
    let Scan {
        function,
        kept_arguments,
        ..
    } = sel.scan;
    let Selection {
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
        let row = handler_in_lane(sel.scan.typed, backward_jump, acc, op as usize);
        row.map(
            |row| match row_near::<ARGUMENTS_COUNT>(row.handler.kind()) {
                Some(handler) => Pick::Specialized(LaneHandler { handler, ..row }),
                None => Pick::Row(row),
            },
        )
    } else if quench_runtime::staged::local_read_family(op)
        && function.arguments_slot == u16::try_from(instruction.local_slot()).ok()
        && let Some(kept) = *kept_arguments.get_or_init(|| function.kept_arguments())
    {
        kept_local_read_row(sel, kept)
    } else {
        selected_group_3(sel)
    }
}

/// The row of a local read of a keeping activation's `arguments` binding, which it may leave
/// unmaterialized: the object is made where no forwarding call follows the read and the activation
/// keeps its values to its last read (`KeptArguments::Passes`); else the marker (`EnvironmentFrame::arguments_binding`).
#[cfg(feature = "lane")]
fn kept_local_read_row(
    sel: Selection<'_, '_>,
    kept: quench_runtime::bytecode::KeptArguments,
) -> Option<Pick> {
    let Scan { decoded, .. } = sel.scan;
    let Selection {
        pc,
        instruction,
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    let forwards = decoded.get(pc + 1).is_some_and(|next| {
        quench_runtime::staged::forwarded_call_family(next.op())
            && next.call_window().last() == Some(instruction.result_register())
    });
    let object = kept == quench_runtime::bytecode::KeptArguments::Passes && !forwards;
    handler_in_lane(sel.scan.typed, backward_jump, acc, op as usize).and_then(|row| {
        lane_frame::kept_row(row.handler.kind(), object)
            .map(|handler| Pick::Specialized(LaneHandler { handler, ..row }))
    })
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "lane")]
fn selected_group_3(sel: Selection<'_, '_>) -> Option<Pick> {
    let Scan { decoded, .. } = sel.scan;
    let Selection {
        pc,
        instruction,
        op,
        ..
    } = sel;
    if quench_runtime::staged::calls(op) && iteration_step_in_lane(decoded, pc) {
        Some(Pick::Specialized(LaneHandler {
            handler: iteration_step_row(decoded, pc),
            produces: false,
        }))
    } else if spreads_rest_view(instruction) {
        Some(Pick::Specialized(LaneHandler {
            handler: lane_row!(call_rest_miss),
            produces: false,
        }))
    } else {
        selected_group_4(sel)
    }
}

/// The protocol row of an iteration step at `pc`, by the shape of the step (`selected_group_3`).
#[cfg(feature = "lane")]
fn iteration_step_row(decoded: &[WideInstruction], pc: usize) -> LaneRow {
    match for_of_step_in_lane(decoded, pc) {
        Some(ForOfTest::Emitted) => protocol_handler::<
            { quench_runtime::bytecode::index::CALL as u16 },
            ACC_NONE,
            { protocol_family::ITERATION | protocol_misses::iteration::READS_EMITTED as u16 },
        >(),
        Some(ForOfTest::Threaded) => protocol_handler::<
            { quench_runtime::bytecode::index::CALL as u16 },
            ACC_NONE,
            { protocol_family::ITERATION | protocol_misses::iteration::READS_THREADED as u16 },
        >(),
        None if binding_step_in_lane(decoded, pc) => protocol_handler::<
            { quench_runtime::bytecode::index::CALL as u16 },
            ACC_NONE,
            { protocol_family::ITERATION | protocol_misses::iteration::BINDING as u16 },
        >(),
        None => protocol_handler::<
            { quench_runtime::bytecode::index::CALL as u16 },
            ACC_NONE,
            { protocol_family::ITERATION | protocol_misses::iteration::STEP as u16 },
        >(),
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "lane")]
fn selected_group_4(sel: Selection<'_, '_>) -> Option<Pick> {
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
        Some(Pick::Specialized(LaneHandler {
            handler: lane_frame::checked_local_hand(op),
            produces: false,
        }))
    } else {
        selected_group_5(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "lane")]
fn selected_group_5(sel: Selection<'_, '_>) -> Option<Pick> {
    let Scan { wasm, .. } = sel.scan;
    let Selection {
        instruction, op, ..
    } = sel;
    if quench_runtime::staged::reads_named_field(op) && sinks_field_in_lane(instruction) {
        Some(Pick::Specialized(LaneHandler {
            handler: lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, SINK_SITE, false),
            produces: false,
        }))
    } else if op.immediate_layout() == ImmediateLayout::ConstructCountAndFlags
        && ImmediateLayout::super_construct(instruction.imm())
    {
        // `super(...)`: the parent activated over the derived activation the lane runs (`derived_frames`).
        Some(Pick::Specialized(LaneHandler {
            handler: lane_row!(derived_frames::super_construct_in_lane),
            produces: false,
        }))
    } else if let Some(kind) = returning_kind(instruction) {
        Some(Pick::Specialized(LaneHandler {
            handler: returning_handler(kind),
            produces: false,
        }))
    } else if let Some(handler) = wasm.then(|| wasm_lane_handler(instruction)).flatten() {
        handler.map(Pick::Specialized)
    } else {
        selected_group_6(sel)
    }
}

/// One group of the record's handler selection: its branches in order, then the next group.
#[cfg(feature = "lane")]
fn selected_group_6(sel: Selection<'_, '_>) -> Option<Pick> {
    let Selection {
        op,
        acc,
        backward_jump,
        ..
    } = sel;
    handler_in_lane(sel.scan.typed, backward_jump, acc, op as usize).map(Pick::Row)
}
