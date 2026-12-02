//! dispatch_fast: handlers and fits.
#![allow(unused_imports)]
use super::*;

/// The liveness mask the record two past the call's `pc` reads (`call_awaited_marked_in_lane`).
const MASK_AHEAD: usize = 2;
/// The first opcode past the table's first 256, which only generated rows serve (`handler_for`).
const FIRST_GENERATED_OP: u16 = 256;

/// The handler serving opcode `OP` whose accumulator field is `ACC`, derived
/// from the opcode's semantic family; `None` when the general path executes
/// the opcode.
pub(super) const fn handler_for<const OP: u16, const BACKWARD: bool, const ACC: u8>()
-> Option<LaneHandler> {
    let Some(op) = Op::from_index(OP as usize) else {
        return None;
    };
    // Past the first 256 opcodes only generated rows run in the lane; the rest leave it, as
    // before the table covered them, and instantiate nothing.
    if OP >= FIRST_GENERATED_OP && !admits_row(op) && !jumps_by_row(op) {
        return None;
    }
    if jumps_by_row(op) {
        return Some(LaneHandler {
            handler: row_jump!(
                OP,
                BACKWARD,
                FLAG_UNREAD,
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK },
                { quench_runtime::staged::NO_LINK }
            ),
            produces: false,
        });
    }
    if admits_row(op) {
        return Some(LaneHandler {
            handler: generated_row!(OP, ACC, FLAG_UNREAD),
            produces: row_produces(op),
        });
    }
    let handler: Handler = match other_handler(op) {
        Some(handler) => handler,
        None => return None,
    };
    Some(LaneHandler {
        handler,
        produces: false,
    })
}

/// The handlers of a class's private elements, none of which runs guest code: a field's
/// definition, a method's brand, and the brand checks of a read and of `#x in`.
pub(super) const fn private_element_handler(opcode: Op) -> Option<Handler> {
    match opcode {
        _ if quench_runtime::staged::private_field_definition_family(opcode) => {
            Some(protocol_row!(
                { quench_runtime::bytecode::PRIVATE_FIELD_DEFINE as u16 },
                ACC_NONE,
                {
                    protocol_family::PRIVATE | protocol_misses::private::DEFINE_PRIVATE_FIELD as u16
                }
            ) as Handler)
        }
        _ if quench_runtime::staged::private_name_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::PRIVATE_NAME_MARK as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::MARK_PRIVATE_NAME as u16 }
        ) as Handler),
        _ if quench_runtime::staged::private_check_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::PRIVATE_CHECK as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::CHECK_PRIVATE as u16 }
        ) as Handler),
        _ if quench_runtime::staged::private_in_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::PRIVATE_IN as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::PRIVATE_IN as u16 }
        ) as Handler),
        _ => None,
    }
}

/// Handlers that neither produce nor read the accumulator, apart from the
/// branch tests, which read it.
pub(super) const fn other_handler(opcode: Op) -> Option<Handler> {
    match opcode {
        // The lane's synthetic prologue records: their staged rows, which the lane's activations start at.
        quench_runtime::bytecode::TIER_PROLOGUE => Some(tier_prologue_row()),
        quench_runtime::bytecode::BODY_ENTRY => Some(body_entry_row()),
        // A raising record unwinds in the lane where a handler takes it (`handler_edges::throw_record`).
        _ if opcode.raises() => Some(handler_edges::throw_record),
        // A derived constructor's `this` binding in its own frame (`derived_frames`).
        _ if opcode.binds_this() => Some(derived_frames::bind_this_in_frame),
        _ if quench_runtime::staged::field_read_family(opcode) => Some(row_get_field_first),
        // merge: theirs' `lane_set_object_field_own` / `lane_set_this_field_own` are undefined; HEAD's `field_store_row` serves both receivers.
        _ if opcode.field_store().is_some() => match opcode.field_store() {
            Some(store) => Some(field_store_row(store)),
            None => None,
        },
        _ if quench_runtime::staged::property_record_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::PROPERTY_RECORD_DEFINE as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::DEFINE_PROPERTY_RECORD as u16 }
        ) as Handler),
        _ if quench_runtime::staged::field_definition_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::FIELD_DEFINE as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::DEFINE_FIELD as u16 }
        ) as Handler),
        _ if private_element_handler(opcode).is_some() => private_element_handler(opcode),
        _ if quench_runtime::staged::copy_properties_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::COPY_DATA_PROPERTIES as u16 },
            ACC_NONE,
            { protocol_family::PRIVATE | protocol_misses::private::COPY_DATA_PROPERTIES as u16 }
        ) as Handler),
        _ if opcode.steps_in_lane() => Some(general_step_in_lane),
        _ if quench_runtime::staged::element_read_family(opcode) => {
            Some(protocol_row!(ELEMENT_READ, ACC_NONE, {
                protocol_family::ELEMENT | protocol_misses::element::GET_INDEX as u16
            }) as Handler)
        }
        _ if quench_runtime::staged::element_write_family(opcode) => {
            Some(protocol_row!(ELEMENT_WRITE, ACC_NONE, {
                protocol_family::ELEMENT | protocol_misses::element::SET_INDEX as u16
            }) as Handler)
        }
        _ if quench_runtime::staged::known_call_family(opcode) => Some(known_call_handler()),
        _ if quench_runtime::staged::call_family(opcode) => {
            Some(script_call_row(ANY_ARGC, false, false))
        }
        _ if quench_runtime::staged::call_array_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::CALL_ARRAY as u16 },
            ACC_NONE,
            { protocol_family::NATIVE_CALL | protocol_misses::native_call::CALL_ARRAY as u16 }
        ) as Handler),
        _ if quench_runtime::staged::call_spread_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::CALL_SPREAD as u16 },
            ACC_NONE,
            { protocol_family::NATIVE_CALL | protocol_misses::native_call::CALL_SPREAD as u16 }
        ) as Handler),
        _ if quench_runtime::staged::delete_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::DELETE_ROW as u16 },
            ACC_NONE,
            { protocol_family::ELEMENT | protocol_misses::element::DELETE as u16 }
        ) as Handler),
        _ if quench_runtime::staged::construction_family(opcode) => Some(protocol_handler::<
            { quench_runtime::bytecode::CONSTRUCT_ROW as u16 },
            ACC_NONE,
            { protocol_family::CONSTRUCT | protocol_misses::construct::SCRIPT_CONSTRUCT as u16 },
        >()),
        _ if quench_runtime::staged::forwarded_call_family(opcode) => Some(protocol_row!(
            { quench_runtime::bytecode::FORWARDED_CALL as u16 },
            ACC_NONE,
            { protocol_family::ENTRY | protocol_misses::entry::FORWARD_CALL as u16 }
        )),
        _ if quench_runtime::staged::return_family(opcode) => Some(return_row!(
            quench_runtime::bytecode::RETURN_ROW,
            returning_code(RETURN_KIND, NOT_LEAF)
        )),
        _ if generator_yields::suspend_handler(opcode).is_some() => {
            generator_yields::suspend_handler(opcode)
        }
        _ => None,
    }
}

pub(super) const fn flatten_rows(
    rows: [[Option<LaneHandler>; TABLE_ROW as usize]; TABLE_ROWS],
) -> [Option<LaneHandler>; TABLE_SLOTS] {
    let mut table = [None; TABLE_SLOTS];
    let mut slot = 0;
    while slot < TABLE_SLOTS {
        table[slot] = rows[slot / TABLE_ROW as usize][slot % TABLE_ROW as usize];
        slot += 1;
    }
    table
}

/// Whether the lane may run `instruction` from its view record: every
/// register it names lies inside the register file and carries no flag.
pub(crate) fn fields_fit_in_lane(instruction: WideInstruction, function: &Function) -> bool {
    let registers = function.registers;
    let op = instruction.op();
    let fields = [
        (InstructionField::A, instruction.a()),
        (InstructionField::B, instruction.b()),
        (InstructionField::C, instruction.c()),
    ];
    let numeric_local = instruction.writes_numeric_local()
        && instruction.a() & quench_runtime::bytecode::RETURN_REGISTER == 0
        && instruction.result_register() < function.locals;
    let registers_fit = fields
        .iter()
        .all(|&(field, value)| field_fits(instruction, op, field, value, registers, numeric_local));
    let window_fits = op.field_layout(InstructionField::B) != FieldLayout::RegisterWindowBase
        || u32::from(instruction.b()) + u32::from(instruction.c()) <= u32::from(registers);
    let pair_fits = op.immediate_layout() != ImmediateLayout::RegisterPair || {
        let (first, second) = ImmediateLayout::register_pair(instruction.imm());
        first < registers && second < registers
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
            instruction.result_register() < registers
        }
        layout => register_layout_fits(layout, value, registers),
    }
}

/// Whether the operand `value` of a field laid out as `layout` names a register of a frame of `registers`.
fn register_layout_fits(layout: FieldLayout, value: u16, registers: u16) -> bool {
    match layout {
        FieldLayout::FieldBase => field_base_fits(value, registers),
        FieldLayout::OptionalRegister | FieldLayout::OptionalReadRegister => value
            .checked_sub(quench_runtime::bytecode::OPTIONAL_REGISTER_BIAS)
            .is_none_or(|register| register < registers),
        FieldLayout::Operand => operand_fits(value, registers),
        layout => !layout.is_register_field() || value < registers,
    }
}

fn field_base_fits(value: u16, registers: u16) -> bool {
    value == quench_runtime::bytecode::FieldBase::NESTED
        || quench_runtime::bytecode::FieldBase(value)
            .register_index()
            .is_none_or(|register| register < registers)
}

fn operand_fits(value: u16, registers: u16) -> bool {
    let operand = quench_runtime::bytecode::Operand(value);
    operand.kind() != Some(quench_runtime::bytecode::OperandKind::Register)
        || operand.payload() < registers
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

/// The record operand of `instruction` at `pc`, or `None` when its jump or
/// constant cannot be resolved.
pub(crate) fn operand_in_lane(
    instruction: WideInstruction,
    pc: usize,
    constants: &[Value],
) -> Option<LaneOperand> {
    let record = std::mem::size_of::<LaneInstruction>() as isize;
    Some(match instruction.op().immediate_role() {
        ImmediateRole::JumpTarget => {
            let distance = isize::try_from(instruction.imm()).ok()? - isize::try_from(pc).ok()?;
            LaneOperand {
                jump: distance.checked_mul(record)?,
            }
        }
        // A case selector reads its run of constants from the context by index, as a constant
        // array reads its elements' (the `MakeConstArray` row).
        ImmediateRole::ConstantIndex
            if quench_runtime::staged::selects_string_case(instruction.op())
                || quench_runtime::staged::const_array_family(instruction.op()) =>
        {
            let start = instruction.imm() as usize;
            constants.get(start..start.checked_add(usize::from(instruction.b()))?)?;
            LaneOperand {
                imm: instruction.imm(),
            }
        }
        ImmediateRole::ConstantIndex => LaneOperand {
            constant: *constants.get(instruction.imm() as usize)?,
        },
        _ if holds_field_hint(instruction.op()) => LaneOperand {
            field: FieldOperand {
                imm: instruction.imm(),
                shape: quench_runtime::vm::NO_FIELD_RECEIVER,
            },
        },
        _ if instruction.op().makes_script_call() => LaneOperand {
            call: CallOperand {
                imm: instruction.imm(),
                memo: NO_READ_MEMO,
            },
        },
        _ => LaneOperand {
            imm: instruction.imm(),
        },
    })
}

/// A `Call` runs in the lane only as the general loop pushes one in place: it evaluates no
/// direct or parameter-scope `eval`, which a window activation's call record runs apart (`lane_eval`). It, `GetField`, `Unary` and `Binary` may return their
/// result from the frame (`returns_in_lane`, `returning_miss`); a returning record runs no
/// other result flag.
pub(super) fn call_fits_in_lane(instruction: WideInstruction) -> bool {
    match instruction.op() {
        _ if quench_runtime::staged::call_family(instruction.op())
            || quench_runtime::staged::call_array_family(instruction.op())
            || quench_runtime::staged::call_spread_family(instruction.op()) =>
        {
            returns_in_lane(instruction)
                && !instruction.direct_eval()
                && !instruction.parameter_eval()
        }
        _ if quench_runtime::staged::forwarded_call_family(instruction.op()) => {
            returns_in_lane(instruction)
        }
        // `super(...)` takes either argument form (`derived_frames::super_construct_in_frame`).
        _ if quench_runtime::staged::construction_family(instruction.op()) => {
            returns_in_lane(instruction)
                && (instruction.is_super_construct()
                    || !ImmediateLayout::construct_array_arguments(instruction.imm()))
        }
        _ if quench_runtime::staged::field_read_family(instruction.op()) => {
            returns_in_lane(instruction) || sinks_field_in_lane(instruction)
        }
        _ if quench_runtime::staged::unary_family(instruction.op())
            || quench_runtime::staged::object_pair_family(instruction.op())
            || quench_runtime::staged::super_const_array_family(instruction.op())
            || quench_runtime::staged::object_literal_family(instruction.op()) =>
        {
            returns_in_lane(instruction)
        }
        _ if quench_runtime::staged::binary_family(instruction.op())
            && instruction.returns_from_frame() =>
        {
            returns_in_lane(instruction)
        }
        _ if spreads_rest_view(instruction) => returns_in_lane(instruction),
        _ => true,
    }
}

/// Whether `instruction`'s staged row is a call spreading a rest parameter kept as a view
/// (`Passing::Rest`): the interpreter's own decode names it, so no opcode is listed here.
// HAND-WRITTEN [Operation SpreadCall]
// Why: decodes the row by name and matches SpreadCall with rest passing to choose the spread form.
// Delete by: a reads query on the staged row (staged/effects.rs) for the rest spread replaces this decode and match.
pub(super) fn spreads_rest_view(instruction: WideInstruction) -> bool {
    matches!(
        quench_runtime::staged::Operation::<u64, ()>::decode_names(instruction),
        Some(quench_runtime::staged::Operation::SpreadCall {
            passing: quench_runtime::staged::Passing::Rest,
            ..
        })
    )
}

/// A `Call` record's operand, flagged when only the `Await` right after the call reads its
/// result: the await overwrites the result register, or liveness (`live`) shows it dead after
/// the await. A settling call there makes its promise only where one becomes observable
/// (`ImmediateLayout::LANE_CALL_RESULT_AWAITED_FLAG`). Liveness is derived only for a call
/// followed by an `Await`, of a function whose suspension derives it anyway
/// (`Vm::suspend_activation`).
pub(super) fn call_awaited_marked_in_lane<'live>(
    operand: LaneOperand,
    decoded: &[WideInstruction],
    pc: usize,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> LaneOperand {
    let call = decoded[pc];
    let Some(&awaited) = decoded.get(pc + 1) else {
        return operand;
    };
    if !quench_runtime::staged::calls(call.op())
        || call.result_flags() != 0
        || !quench_runtime::staged::awaits(awaited.op())
    {
        return operand;
    }
    let result = call.result_register();
    let feeds = awaited.register_b() == result
        && (awaited.result_register() == result
            || live()
                .and_then(|masks| masks.get(pc + MASK_AHEAD))
                .is_some_and(|live| {
                    quench_runtime::compile::liveness::register_dead(live, usize::from(result))
                }));
    if !feeds {
        return operand;
    }
    // SAFETY: a `Call`'s operand is its immediate (`operand_in_lane`).
    let imm = unsafe { operand.imm };
    LaneOperand {
        imm: imm | ImmediateLayout::LANE_CALL_RESULT_AWAITED_FLAG,
    }
}

/// A `Call` record's operand, flagged when liveness (`live`, the registers live before each
/// pc) shows its result register dead after the call: nothing reads the value the callee
/// returns (`ImmediateLayout::lane_call_result_used`).
pub(super) fn call_result_marked_in_lane<'live>(
    operand: LaneOperand,
    instruction: WideInstruction,
    pc: usize,
    live: &dyn Fn() -> Option<&'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>>,
) -> LaneOperand {
    if !quench_runtime::staged::calls(instruction.op()) {
        return operand;
    }
    let Some(masks) = live() else {
        return operand;
    };
    if !quench_runtime::compile::liveness::call_result_dead(instruction, pc, masks) {
        return operand;
    }
    // SAFETY: a `Call`'s operand is its immediate (`operand_in_lane`).
    let imm = unsafe { operand.imm };
    LaneOperand {
        imm: imm | ImmediateLayout::LANE_CALL_RESULT_UNUSED_FLAG,
    }
}

/// Whether the `Call` at `pc` is an iteration step: no arguments, its result checked by the
/// `RequireIteratorResult` after it, as the compiler emits a for-of or destructuring step,
/// whose result register only the step's own `done` and `value` reads take
/// (`iterator_step_miss`).
pub(super) fn iteration_step_in_lane(decoded: &[WideInstruction], pc: usize) -> bool {
    let call = decoded[pc];
    call.result_flags() == 0
        && ImmediateLayout::argument_count(call.imm()) == 0
        && decoded.get(pc + 1).is_some_and(|next| {
            quench_runtime::staged::requires_iterator_result(next.op())
                && next.register_b() == call.result_register()
        })
}

/// How the iteration step at `pc` (`iteration_step_in_lane`) begins a for-of step: after its
/// `RequireIteratorResult`, a plain read of the result into a register, a test of that
/// register (`ForOfTest`), and a second plain read of the result where the body begins.
/// `iterator_step_reads_miss` then makes the reads from the step itself; their atoms it
/// tests as it runs.
pub(super) fn for_of_step_in_lane(decoded: &[WideInstruction], pc: usize) -> Option<ForOfTest> {
    let result = decoded[pc].result_register();
    let record = |offset: usize| decoded.get(pc + offset).copied();
    let reads_result = |offset: usize| {
        record(offset).is_some_and(|read| {
            quench_runtime::staged::reads_named_field(read.op())
                && read.result_flags() == 0
                && read.b() == result
        })
    };
    record(FOR_OF_REQUIRE_RESULT).filter(|require| {
        quench_runtime::staged::meaning_fast::require_iterator_result_operand(*require).is_some()
    })?;
    let done = record(FOR_OF_DONE_READ)
        .filter(|_| reads_result(FOR_OF_DONE_READ))?
        .result_register();
    let test = record(FOR_OF_DONE_TEST).filter(|test| test.a() == done)?;
    let form = match quench_runtime::staged::truth_jump(test.op())? {
        false => ForOfTest::Emitted,
        true => ForOfTest::Threaded,
    };
    let exit = record(form.exit())?;
    let leaves = (if form == ForOfTest::Emitted {
        quench_runtime::staged::jump_family(exit.op())
    } else {
        quench_runtime::staged::truth_jump(exit.op()) == Some(true)
    }) && exit.jump_target() as usize > pc + form.value_read();
    let enters =
        form == ForOfTest::Threaded || test.jump_target() as usize == pc + form.value_read();
    (leaves && enters && reads_result(form.value_read())).then_some(form)
}
