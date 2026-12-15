//! The jump rows: a jump by its record, a backward jump's row, and the comparison jump's handler.

use super::*;

use quench_runtime::staged::JumpEffect;

/// Project a single, paired or chained jump through the same continuation.
/// The row is a thunk so admission always precedes any window writes.
#[inline(always)]
pub(super) fn project_jump<const OP: u16>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    backward: bool,
    view: Carried,
    row: impl FnOnce() -> Step<u64, LaneControl>,
) -> Option<Resumed> {
    let effect = const { JumpEffect::of(LaneFields::<OP>::OPCODE) };
    let carried = match effect {
        JumpEffect::ControlOnly => view,
        JumpEffect::WritesRegisters => {
            // SAFETY: the lane owns its context. When collection is due
            // the general row must publish the target's live roots.
            if backward && unsafe { (*cx).fuel == 0 && vm(cx).collection_due() } {
                return Some(Resumed::Exit(exit(cx, LaneExit::At(ip as usize))));
            }
            Carried::past_result(view)
        }
    };
    Some(match row() {
        Step::Control(LaneControl::Edge(Edge::Target)) => {
            take_jump(cx, r, ip, backward, carried, effect)
        }
        Step::Control(LaneControl::Edge(Edge::Entry(k))) => {
            // SAFETY: validation places all table entries after the branch.
            let entry = unsafe { ip.add(1 + k as usize) };
            take_jump(cx, r, entry, backward, carried, JumpEffect::ControlOnly)
        }
        Step::Control(LaneControl::Edge(Edge::Following)) | Step::Value(_) => {
            Resumed::At(r, following(ip), carried)
        }
        Step::Unresolved => return None,
        Step::Control(_) => unreachable!("a jump only selects a successor"),
    })
}

/// Where opcode `op`'s jump row leaves when its words do not decide the edge: a comparison the
/// frame leaves takes the lane's comparison chain (`binary_false_chain_miss`); any other, a truth
/// test of a heap value among them, takes the VM's general step.
pub(super) const fn jump_row_miss<const BACKWARD: bool>(op: Op) -> Handler {
    match quench_runtime::staged::miss(op) {
        quench_runtime::staged::Miss::CompareChain => {
            super::super::binary_false_chain_miss::<BACKWARD>
        }
        _ => general_step_in_lane,
    }
}

/// Whether opcode `op` runs its generated jump row (`row_jump`): a jump the flow decoder
/// stages (`RowStep::Flow`), a loop's exit (`LANE_LOOP_EXIT`), whose names row makes its step and
/// its edge, a jump whose row answers its edge from a comparison (`staged::compare_jump`), or a
/// Wasm branch table, whose edge is the entry its index picks (`Edge::Entry`).
pub(crate) const fn jumps_by_row(op: Op) -> bool {
    quench_runtime::staged::wasm_branch_table(op)
        || (op.control_flow_layout().jumps()
            && (matches!(quench_runtime::staged::row_step(op), quench_runtime::staged::RowStep::Flow)
                || op
                    .traits()
                    .has(quench_runtime::bytecode::Traits::LANE_LOOP_EXIT)
                || quench_runtime::staged::compare_jump(op)
                || quench_runtime::staged::wasm_i32_jump(op)))
}

/// Opcode `OP`'s jump row in direction `backward`.
pub(crate) const fn jump_row<const OP: u16>(backward: bool) -> LaneRow {
    if backward {
        lane_row!(
            row_jump;
            OP,
            true,
            FLAG_UNREAD
        )
    } else {
        lane_row!(
            row_jump;
            OP,
            false,
            FLAG_UNREAD
        )
    }
}

/// The instance of `row_jump_noted` with these const parameters (`sharded_handler!`).
macro_rules! row_jump_noted {
    ($($param:expr),+ $(,)?) => {
        const { crate::dispatch_fast::lane_frame::row_jump_noted_handler::<$({ $param }),+>() }
    };
}

/// The body of a comparison jump row (`row_jump`, and its twin `row_jump_noted`, which records nothing):
/// `$notes` says whether the row notes its compare operands while its form is not yet settled.
macro_rules! row_jump_body {
    ($notes:expr, $cx:ident, $r:ident, $ip:ident, $i:ident, $view:ident) => {{
        let cx = $cx;
        let r = $r;
        let ip = $ip;
        let i = $i;
        let view = $view;
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // A loop site's backward jump (`FLAG_LOOP`) warming up takes its jump here, with the fuel
        // spent here, as the site's body does. Fuel out, or a site past its warm-up, leaves to that
        // body (`loop_jump_miss`), which spends the fuel and decides the site itself.
        if const { FLAG == FLAG_LOOP } {
            let site = i.loop_site();
            if unsafe { (*cx).fuel } == 0 || !site.warm_backedge() {
                sibling!(crate::dispatch_fast::loop_jump_miss, r, ip, view)
            }
            unsafe { (*cx).fuel -= 1 };
            let header = unsafe { ip.byte_offset(site.jump) };
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A comparison jump's operator is a constant of its record: its first run moves the record to
        // the instance whose `FLAG` names the operator (`compare_jump_row`), where the comparison is a
        // constant and its row folds to that operator's test rather than matching every comparison.
        if const { OP == quench_runtime::staged::COMPARE_JUMP_ROW && FLAG == FLAG_UNREAD } {
            // The operator is the record's field A (`binary_operator_field`); the instance is taken only
            // where that operator names the comparison the record decodes to.
            let operator = u32::from(i.a);
            let decodes_so = quench_runtime::staged::meaning_fast::is_compare_jump_of(
                Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).as_ref(),
                operator,
            );
            // A register-constant form's constant is a static fact of the record: it moves into the
            // record's `mode` (zero on an unfused record), which the formed instance reads it from.
            let right = Operand(i.c);
            let constant = right
                .constant_index()
                .and_then(|index| unsafe { &*(*cx).constants }.get(usize::from(index)).copied());
            let formable = right.constant_index().is_none() || constant.is_some();
            // A register tested against a constant `null` or `undefined`: its tag decides it (`Comparison::Nullish`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| nullish_jump_row::<BACKWARD>(operator, constant)) {
                requicken(cx, ip, handler, rewrite::Rule::Quicken);
                sibling!(handler.dispatch(), r, ip, view)
            }
            // A register tested against a constant Boolean (`x === true`, `x !== false`): identity decides it (`Comparison::Boolean`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| boolean_jump_row::<BACKWARD>(operator, constant)) {
                requicken(cx, ip, handler, rewrite::Rule::Quicken);
                sibling!(handler.dispatch(), r, ip, view)
            }
            if decodes_so && formable && let Some(handler) = compare_jump_row::<BACKWARD>(operator, Operand(i.b), right) {
                if let Some(constant) = constant.filter(|_| formed_with_constant(operator, Operand(i.b), right)) {
                    // SAFETY: `ip` is this record of the running view, whose handler changes with it here.
                    unsafe { (*ip.cast_mut()).mode = constant.to_bits() };
                }
                requicken(cx, ip, handler, rewrite::Rule::Quicken);
                sibling!(handler.dispatch(), r, ip, view)
            }
        }
        // `instanceof` of two registers decides its steady case under the constructor's proof
        // (`Vm::record_instanceof`, which calls nothing) before anything spills; any other case is the
        // plain `instanceof` instance's, which runs the whole decision.
        if const { FLAG == FLAG_COMPARE_INSTANCEOF } {
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            let Some(holds) = unsafe { vm(cx) }.record_instanceof(r.get(i.b & payload), r.get(i.c & payload)) else {
                sibling!(plain_compare_jump::<BACKWARD>(slot_operator(INSTANCEOF_SLOT)).dispatch(), r, ip, view)
            };
            let negate = Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).is_some_and(|row| row.jumps_when_false());
            if holds != negate {
                resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, view, JumpEffect::ControlOnly))
            }
            next!(cx, r, following(ip), view)
        }
        // SAFETY: `compare_jump_row` chose a formed instance from the record's own operand kinds.
        if let Some(constant) = const { compare_operands(FLAG) } {
            unsafe {
                std::hint::assert_unchecked(Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register));
                std::hint::assert_unchecked(Operand(i.c).kind() == Some(if constant { quench_runtime::bytecode::OperandKind::Constant } else { quench_runtime::bytecode::OperandKind::Register }));
            }
        }
        let fields = LaneFields::<OP>(i);
        // A loop's exit decodes by its names row (`ForInNext`), any other jump by the flow decoder.
        let decoded = if let Some((strict, negated, null)) = const { nullish_flag(FLAG) } {
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            let expected = if null { quench_runtime::ValueType::Null } else { quench_runtime::ValueType::Undefined };
            quench_runtime::staged::meaning_fast::compare_jump_with(
                Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)),
                |_, left, right| (
                    quench_runtime::staged::Comparison::Nullish { expected, strict, negated },
                    quench_runtime::bytecode::Operand(left.0 & payload),
                    right,
                ),
            )
        } else if let Some((expected, negated)) = const { boolean_flag(FLAG) } {
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            quench_runtime::staged::meaning_fast::compare_jump_with(
                Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)),
                |_, left, right| (
                    quench_runtime::staged::Comparison::Boolean { expected, negated },
                    quench_runtime::bytecode::Operand(left.0 & payload),
                    right,
                ),
            )
        } else if const { compare_flag(FLAG).is_some() } {
            quench_runtime::staged::meaning_fast::compare_jump_with(
                Operation::decode_generic(quench_runtime::staged::Fields::wide(fields)),
                |_, left, right| {
                    // The instance's operand form: the tags it fixes, so the operand reads test none.
                    const CONSTANT_TAG: u16 = (quench_runtime::bytecode::OperandKind::Constant as u16) << 14;
                    let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
                    let (left, right) = match const { compare_operands(FLAG) } {
                        Some(false) => (quench_runtime::bytecode::Operand(left.0 & payload), quench_runtime::bytecode::Operand(right.0 & payload)),
                        Some(true) => (quench_runtime::bytecode::Operand(left.0 & payload), quench_runtime::bytecode::Operand((right.0 & payload) | CONSTANT_TAG)),
                        None => (left, right),
                    };
                    (quench_runtime::staged::Comparison::of_operator(const { match compare_flag(FLAG) { Some(operator) => operator, None => 0 } }), left, right)
                },
            )
        } else {
            fields.decode()
        };
        let Some(operation) = decoded else {
            sibling!(general_step_in_lane, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        // A comparison jump steps over its operator frame (`operator_frame_row`), any other jump over the lane frame.
        macro_rules! compare_form { ($frame:ident) => {
            // A register-constant form reads its constant from the record (`mode`, set where the record took
            // this instance), not from the program's constants behind a bounds test.
            if const { matches!(compare_operands(FLAG), Some(true)) } {
                $frame.reads = $frame.reads.with_immediate(Value::from_bits(i.mode));
            }
            // A proven instance's operands are int32s the view's kinds prove (`proven_compare_jump`), which the
            // staged comparison reads untagged, as `operator_row`'s proven forms do.
            if const { proven_compare_flag(FLAG) } { $frame.operands_int = true; }
        } }
        let result = project_jump::<OP>(cx, r, ip, BACKWARD, view, || if const { operator_frame_row(LaneFields::<OP>::OPCODE) } {
            let notes = const { $notes && notes_compare_operands(OP, FLAG) };
            let mut operator = operator_frame::<OP, ACC_NONE>(cx, r, ip, view, notes);
            compare_form!(operator);
            // A comparison instance's operation is a `CompareJump` by its decode (`compare_jump_with`): its
            // step is that kind's alone, not every operator's.
            let step = if const { compares_alone(FLAG) } {
                operator.step_of::<OP, { quench_runtime::staged::op_kind::COMPARE_JUMP }>(operation)
            } else {
                operator.step::<OP>(operation)
            };
            // The staged row consumes its feedback slot only on a widened pair. Once
            // settled, the twin skips observation entirely, including the tag reads.
            if notes && operator.feedback.is_none() && !matches!(step, Step::Unresolved)
                && unsafe { crate::dispatch_fast::operand_feedback::form_noted(cx, ip, false) }
            {
                requicken(cx, ip, lane_row!(row_jump_noted; OP, BACKWARD, FLAG), rewrite::Rule::Quicken);
            }
            step
        } else {
            let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
            compare_form!(frame);
            step_row::<OP, _>(&mut stage, &mut frame, operation)
        });
        let Some(resumed) = result else {
            sibling!(const { jump_row_miss::<BACKWARD>(LaneFields::<OP>::OPCODE) }, r, ip, view)
        };
        resume!(cx, resumed)
    }}
}

sharded_handler! { view_handler, row_jump_shards, row_jump_handler, [OP];
    /// The lane handler of every jump `jumps_by_row` admits, generated from its staged row as
    /// `generated_row` is: the record's decoder (flow, or generic for a comparison) reads it, the row
    /// steps on `Concrete` over the lane's frame, and its edge picks the continuation. A jump to
    /// its target runs the lane's jump (`take_jump`), whose backward edge (`BACKWARD`, which the
    /// view fixes per record) is a safepoint. Its compare operands are noted until their kinds settle.
    pub(crate) fn row_jump<OP: u16, BACKWARD: bool, FLAG: u8>(cx, r, ip, i, view) {
        row_jump_body!(true, cx, r, ip, i, view)
    }
}

sharded_handler! { view_handler, row_jump_noted_shards, row_jump_noted_handler, [OP];
    /// The twin of `row_jump` a comparison jump requickens to once its operand kinds are settled as
    /// Numbers (`form_noted`): the same row, which records no operand feedback.
    pub(crate) fn row_jump_noted<OP: u16, BACKWARD: bool, FLAG: u8>(cx, r, ip, i, view) {
        row_jump_body!(false, cx, r, ip, i, view)
    }
}

/// Whether a comparison-jump instance with flag `flag` decodes only a `CompareJump` (a nullish, Boolean or
/// relational flag), so it steps that kind alone.
const fn compares_alone(flag: u8) -> bool {
    nullish_flag(flag).is_some() || boolean_flag(flag).is_some() || compare_flag(flag).is_some()
}
