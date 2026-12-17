//! dispatch_fast: handlers and fits.
#![allow(unused_imports)]
pub(crate) use crate::compiled::lane_words::fields_fit_in_lane;
use super::*;
use quench_runtime::vm::engine_types::LoopRows;
#[path = "handlers_and_fits/groups.rs"]
mod groups;
pub(crate) use groups::element_protocol_row;
use groups::{
    call_and_delete_handler, construction_and_return_handler, element_and_step_handler,
    record_handler,
};

/// The liveness mask the record two past the call's `pc` reads (`call_awaited_marked_in_lane`).
const MASK_AHEAD: usize = 2;
/// The first opcode past the table's first 256, which only generated rows serve (`lane_handlers`).
const FIRST_GENERATED_OP: u16 = 256;

/// Each projection stores exactly the axes that can change its handler.
/// The generated accumulator rows are linked only for opcodes that use them.
pub(crate) enum LaneHandlers {
    Absent,
    Direct(LaneRow),
    Keyed(&'static [Option<LaneRow>; 2]),
    Jump {
        directions: &'static [LaneRow; 2],
        site: Option<&'static LoopRows>,
    },
    Generated {
        keys: &'static [[LaneRow; ACC_POSITIONS]; 2],
        produces: bool,
    },
}

impl LaneHandlers {
    #[inline]
    pub(crate) const fn select(&self, typed: bool, backward: bool, acc: u8) -> Option<LaneHandler> {
        let (handler, produces) = match self {
            Self::Absent => return None,
            Self::Direct(row) => (*row, false),
            Self::Keyed(keys) => match keys[typed as usize] {
                Some(row) => (row, false),
                None => return None,
            },
            Self::Jump { directions, .. } => (directions[backward as usize], false),
            Self::Generated { keys, produces } => (keys[typed as usize][acc as usize], *produces),
        };
        Some(LaneHandler { handler, produces })
    }

    pub(crate) const fn loop_rows(&self) -> Option<LoopRows> {
        match self {
            Self::Jump { site: Some(rows), .. } => Some(**rows),
            _ => None,
        }
    }
}

/// These constants are evaluated only for the corresponding opcode family.
/// A direction or key table exists only when the projection refers to it.
struct Projection<const OP: u16>;

impl<const OP: u16> Projection<OP> {
    const KEYS: [[LaneRow; ACC_POSITIONS]; 2] = [
        super::lane_frame::accumulator_rows::<OP, FLAG_UNREAD, false>(),
        super::lane_frame::accumulator_rows::<OP, FLAG_UNREAD, true>(),
    ];
    const DIRECTIONS: [LaneRow; 2] = [
        super::lane_frame::jump_row::<OP>(false),
        super::lane_frame::jump_row::<OP>(true),
    ];
    const DIRECT: [Option<LaneRow>; 2] = match Op::from_index(OP as usize) {
        Some(op) => [other_handler::<false>(op), other_handler::<true>(op)],
        None => [None; 2],
    };

    /// RowKind identifies the combinator and all its static parameters.
    /// Project out the key rule exactly when both images are identical.
    const fn direct() -> LaneHandlers {
        match Self::DIRECT {
            [None, None] => LaneHandlers::Absent,
            [Some(a), Some(b)] if a.kind().0 == b.kind().0 => LaneHandlers::Direct(a),
            _ => LaneHandlers::Keyed(&Self::DIRECT),
        }
    }

    const SITE: Option<LoopRows> = loop_rows::<OP>();

    const fn generated(op: Op) -> LaneHandlers {
        LaneHandlers::Generated {
            keys: &Self::KEYS,
            produces: row_produces(op),
        }
    }
}

pub(crate) const fn lane_handlers<const OP: u16>() -> LaneHandlers {
    let Some(op) = Op::from_index(OP as usize) else {
        return LaneHandlers::Absent;
    };
    if jumps_by_row(op) {
        return LaneHandlers::Jump {
            directions: &Projection::<OP>::DIRECTIONS,
            site: Projection::<OP>::SITE.as_ref(),
        };
    }
    if admits_row(op) {
        return Projection::<OP>::generated(op);
    }
    if OP >= FIRST_GENERATED_OP {
        return LaneHandlers::Absent;
    }
    Projection::<OP>::direct()
}

/// The rows of a loop site on a backward jump of opcode `OP` (`LoopRows`): any jump its row takes, unconditional or
/// conditional, whose step reads no comparison form (`staged::compare_jump`) or branch table. `None` for any other.
const fn loop_rows<const OP: u16>() -> Option<LoopRows> {
    let Some(op) = Op::from_index(OP as usize) else {
        return None;
    };
    if !jumps_by_row(op) || quench_runtime::staged::compare_jump(op) || quench_runtime::staged::wasm_branch_table(op) {
        return None;
    }
    Some(LoopRows {
        plain: super::lane_frame::jump_row::<OP>(true),
        site: lane_row!(row_jump; OP, true, FLAG_LOOP),
        effect: quench_runtime::staged::JumpEffect::of(op),
    })
}

/// The handlers of a class's private elements, none of which runs guest code: a field's
/// definition, a method's brand, and the brand checks of a read and of `#x in`.
pub(super) const fn private_element_handler(opcode: Op) -> Option<LaneRow> {
    match opcode {
        _ if quench_runtime::staged::private_field_definition_family(opcode) => Some(family_row!(quench_runtime::bytecode::PRIVATE_FIELD_DEFINE, PRIVATE, private::DEFINE_PRIVATE_FIELD)),
        _ if quench_runtime::staged::private_name_family(opcode) => Some(family_row!(quench_runtime::bytecode::PRIVATE_NAME_MARK, PRIVATE, private::MARK_PRIVATE_NAME)),
        _ if quench_runtime::staged::private_check_family(opcode) => Some(family_row!(quench_runtime::bytecode::PRIVATE_CHECK, PRIVATE, private::CHECK_PRIVATE)),
        _ if quench_runtime::staged::private_in_family(opcode) => Some(family_row!(quench_runtime::bytecode::PRIVATE_IN, PRIVATE, private::PRIVATE_IN)),
        _ => None,
    }
}

/// Handlers that neither produce nor read the accumulator, apart from the
/// branch tests, which read it. Its record groups (`groups`) are tried in this order.
pub(super) const fn other_handler<const TYPED: bool>(opcode: Op) -> Option<LaneRow> {
    match opcode {
        // The lane's synthetic prologue records: their staged rows, which the lane's activations start at.
        quench_runtime::bytecode::TIER_PROLOGUE => Some(tier_prologue_row()),
        quench_runtime::bytecode::BODY_ENTRY => Some(body_entry_row()),
        _ => match record_handler::<TYPED>(opcode) {
            Some(handler) => Some(handler),
            None => match element_and_step_handler::<TYPED>(opcode) {
                Some(handler) => Some(handler),
                None => match call_and_delete_handler(opcode) {
                    Some(handler) => Some(handler),
                    None => construction_and_return_handler(opcode),
                },
            },
        },
    }
}

/// The record operand of `instruction` at `pc`, or `None` when its jump or
/// constant cannot be resolved.
pub(crate) fn operand_in_lane(
    instruction: WideInstruction,
    pc: usize,
    constants: &[Value],
) -> Option<LaneOperand> {
    Some(match instruction.op().immediate_role() {
        ImmediateRole::JumpTarget => jump_operand(instruction, pc)?,
        // A case selector reads its run of constants from the context by index, as a constant
        // array reads its elements' (the `MakeConstArray` row).
        ImmediateRole::ConstantIndex
            if quench_runtime::staged::selects_string_case(instruction.op())
                || quench_runtime::staged::const_array_family(instruction.op()) =>
        {
            constant_run_operand(instruction, constants)?
        }
        ImmediateRole::ConstantIndex => LaneOperand {
            constant: *constants.get(instruction.imm() as usize)?,
        },
        _ if holds_field_hint(instruction.op()) => LaneOperand {
            field: FieldOperand {
                imm: instruction.imm(),
                shape: quench_edge::ShapeId::from_raw(quench_runtime::vm::NO_FIELD_RECEIVER),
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

/// The jump operand of a record at `pc` whose immediate is its target: the distance to it in records.
fn jump_operand(instruction: WideInstruction, pc: usize) -> Option<LaneOperand> {
    let record = std::mem::size_of::<LaneInstruction>() as isize;
    let distance = isize::try_from(instruction.imm()).ok()? - isize::try_from(pc).ok()?;
    Some(LaneOperand {
        jump: distance.checked_mul(record)?,
    })
}

/// The run of `b` constants from `imm` that a case selector or constant array reads, which must lie in `constants`.
fn constant_run_operand(instruction: WideInstruction, constants: &[Value]) -> Option<LaneOperand> {
    let start = instruction.imm() as usize;
    constants.get(start..start.checked_add(usize::from(instruction.b()))?)?;
    Some(LaneOperand {
        imm: instruction.imm(),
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
        _ if quench_runtime::staged::construction_family(instruction.op()) => {
            construction_fits_in_lane(instruction)
        }
        _ if quench_runtime::staged::field_read_family(instruction.op()) => {
            returns_in_lane(instruction) || sinks_field_in_lane(instruction)
        }
        _ => returned_value_fits(instruction),
    }
}

/// A construction returns from the frame, and `super(...)` takes either argument form
/// (`derived_frames::super_construct_in_lane`).
fn construction_fits_in_lane(instruction: WideInstruction) -> bool {
    returns_in_lane(instruction)
        && (instruction.is_super_construct()
            || !ImmediateLayout::construct_array_arguments(instruction.imm()))
}

/// Whether a record that neither calls, constructs nor reads a field fits: a unary, object or binary
/// record returning from the frame, and a rest-spread call, return theirs (`returns_in_lane`).
fn returned_value_fits(instruction: WideInstruction) -> bool {
    match instruction.op() {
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
        _ if quench_runtime::staged::meaning_facts::spreads_rest_view(instruction) => returns_in_lane(instruction),
        _ => true,
    }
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
                    quench_runtime::compile::liveness::register_dead(live, result.index())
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
/// (`iterator_step_reads_miss`, `iterator_step_binding_miss`).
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
pub(super) fn for_of_step_in_lane(decoded: &[WideInstruction], pc: usize) -> Option<ForOfTest> {
    let result = decoded[pc].result_register();
    let record = |offset: usize| decoded.get(pc + offset).copied();
    let reads_result = |offset: usize| {
        record(offset).is_some_and(|read| {
            quench_runtime::staged::reads_named_field(read.op())
                && read.result_flags() == 0
                && matches!(
                    read.field_lookup(),
                    Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. })
                        if base.register_index() == Some(result)
                )
        })
    };
    record(FOR_OF_REQUIRE_RESULT).filter(|require| {
        quench_runtime::staged::meaning_fast::require_iterator_result_operand(*require).is_some()
    })?;
    let done = record(FOR_OF_DONE_READ)
        .filter(|_| reads_result(FOR_OF_DONE_READ))?
        .result_register();
    let test = record(FOR_OF_DONE_TEST).filter(|test| test.register_a() == done)?;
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

/// Check every catalog projection against the uncompressed selection rules.
/// Row identity includes the key rule even when two keys share machine code.
#[cfg(test)]
pub(crate) const fn check_lane_projection<const OP: u16>() {
    let rows = lane_handlers::<OP>();
    let mut index = 0;
    while index < 4 * ACC_POSITIONS {
        let typed = index / (2 * ACC_POSITIONS) != 0;
        let back = index / ACC_POSITIONS % 2 != 0;
        let acc = (index % ACC_POSITIONS) as u8;
        let selected = rows.select(typed, back, acc);
        let expected = match Op::from_index(OP as usize) {
            None => None,
            Some(op) if jumps_by_row(op) => Some((
                RowKind::of("row_jump", &[OP as u64, back as u64, FLAG_UNREAD as u64]),
                false,
            )),
            Some(op) if admits_row(op) => Some((
                RowKind::of("generated_row", &[OP as u64, acc as u64, FLAG_UNREAD as u64, typed as u64]),
                row_produces(op),
            )),
            Some(_) if OP >= FIRST_GENERATED_OP => None,
            Some(op) => {
                let direct = if typed { other_handler::<true>(op) } else { other_handler::<false>(op) };
                match direct {
                    Some(row) => Some((row.kind(), false)),
                    None => None,
                }
            }
        };
        match (selected, expected) {
            (Some(row), Some((kind, produces))) => {
                assert!(row.handler.kind().0 == kind.0 && row.produces == produces);
            }
            (None, None) => {}
            _ => panic!("handler availability changed"),
        }
        index += 1;
    }
}
