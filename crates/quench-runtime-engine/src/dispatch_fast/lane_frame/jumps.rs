//! The jump rows: a jump by its record, a backward jump's row, and the comparison jump's handler.

use super::*;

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
/// stages (`Decoder::Flow`), a loop's exit (`LANE_LOOP_EXIT`), whose names row makes its step and
/// its edge, a jump whose row answers its edge from a comparison (`staged::compare_jump`), or a
/// Wasm branch table, whose edge is the entry its index picks (`Edge::Entry`).
pub(crate) const fn jumps_by_row(op: Op) -> bool {
    quench_runtime::staged::wasm_branch_table(op)
        || (op.control_flow_layout().jumps()
            && (matches!(op.staged(), Some(quench_runtime::bytecode::Decoder::Flow))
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
            FLAG_UNREAD,
            quench_runtime::staged::NO_LINK,
            quench_runtime::staged::NO_LINK,
            quench_runtime::staged::NO_LINK
        )
    } else {
        lane_row!(
            row_jump;
            OP,
            false,
            FLAG_UNREAD,
            quench_runtime::staged::NO_LINK,
            quench_runtime::staged::NO_LINK,
            quench_runtime::staged::NO_LINK
        )
    }
}
sharded_handler! { view_handler, row_jump_shards, row_jump_handler, [OP];
    /// The lane handler of every jump `jumps_by_row` admits, generated from its staged row as
    /// `generated_row` is: the record's decoder (flow, or generic for a comparison) reads it, the row
    /// steps on `Concrete` over the lane's frame, and its edge picks the continuation. A jump to
    /// its target runs the lane's jump (`take_jump`), whose backward edge (`BACKWARD`, which the
    /// view fixes per record) is a safepoint. `TEST` (not `NO_LINK`) is a backward jump's `FUSED_TARGET`
    /// target run: its target's `PREFIX` row (or none), then the `COPY` row (or none), then the test `TEST`,
    /// run in this record (`target_run`). Any other `TEST` takes the jump as it always does.
    pub(crate) fn row_jump<OP: u16, BACKWARD: bool, FLAG: u8, PREFIX: u16, COPY: u16, TEST: u16>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        // A loop site's backward jump (`FLAG_LOOP`) warming up takes its jump here, with the fuel
        // spent here, as the site's body does. Fuel out, or a site past its warm-up, leaves to that
        // body (`loop_jump_miss`), which spends the fuel and decides the site itself.
        if const { FLAG == FLAG_LOOP } {
            let site = i.loop_site();
            if unsafe { (*cx).fuel } == 0 || !site.warm_backedge() {
                sibling!(cx, crate::dispatch_fast::loop_jump_miss, r, ip, view)
            }
            unsafe { (*cx).fuel -= 1 };
            let header = unsafe { ip.byte_offset(site.jump) };
            next!(cx, r, header, Carried::script_in(cx, view))
        }
        // A comparison jump's operator is a constant of its record: its first run moves the record to
        // the instance whose `FLAG` names the operator (`compare_jump_row`), where the comparison is a
        // constant and its row folds to that operator's test rather than matching every comparison.
        if const { OP == quench_runtime::staged::COMPARE_JUMP_ROW && FLAG == FLAG_UNREAD
            && PREFIX == quench_runtime::staged::NO_LINK && COPY == quench_runtime::staged::NO_LINK && TEST == quench_runtime::staged::NO_LINK } {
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
            let constant = (right.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then(|| unsafe { &*(*cx).constants }.get(usize::from(right.payload())).copied()).flatten();
            let formable = right.kind() != Some(quench_runtime::bytecode::OperandKind::Constant) || constant.is_some();
            // A register tested against a constant `null` or `undefined`: its tag decides it (`Comparison::Nullish`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| nullish_jump_row::<BACKWARD>(operator, constant)) {
                requicken(cx, ip, handler);
                sibling!(cx, handler.dispatch(), r, ip, view)
            }
            // A register tested against a constant Boolean (`x === true`, `x !== false`): identity decides it (`Comparison::Boolean`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| boolean_jump_row::<BACKWARD>(operator, constant)) {
                requicken(cx, ip, handler);
                sibling!(cx, handler.dispatch(), r, ip, view)
            }
            // A register tested against a direct string constant under strict/value equality: compare word bits first, then string content.
            if decodes_so
                && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(constant) = constant.filter(|c| c.direct_string_index().is_some())
                && let Some(handler) = string_constant_jump_row::<BACKWARD>(operator)
            {
                // SAFETY: `ip` is this record of the running view, whose handler changes with it here.
                unsafe { (*ip.cast_mut()).mode = constant.to_bits() };
                requicken(cx, ip, handler);
                sibling!(cx, handler.dispatch(), r, ip, view)
            }
            if decodes_so && formable && let Some(handler) = compare_jump_row::<BACKWARD>(operator, Operand(i.b), right) {
                if let Some(constant) = constant.filter(|_| formed_with_constant(operator, Operand(i.b), right)) {
                    // SAFETY: `ip` is this record of the running view, whose handler changes with it here.
                    unsafe { (*ip.cast_mut()).mode = constant.to_bits() };
                }
                requicken(cx, ip, handler);
                sibling!(cx, handler.dispatch(), r, ip, view)
            }
        }
        // `instanceof` of two registers decides its steady case under the constructor's proof
        // (`Vm::record_instanceof`, which calls nothing) before anything spills; any other case is the
        // plain `instanceof` instance's, which runs the whole decision.
        if const { FLAG == FLAG_COMPARE_INSTANCEOF && TEST == quench_runtime::staged::NO_LINK } {
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            let Some(holds) = unsafe { vm(cx) }.record_instanceof(r.get(i.b & payload), r.get(i.c & payload)) else {
                sibling!(cx, plain_compare_jump::<BACKWARD>(slot_operator(INSTANCEOF_SLOT)).dispatch(), r, ip, view)
            };
            let negate = Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).is_some_and(|row| row.jumps_when_false());
            if holds != negate {
                resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, view, None))
            }
            next!(cx, r, following(ip), view)
        }
        // Strict/value equality of a register and a direct string constant stored in `i.mode`.
        if const { (FLAG == FLAG_COMPARE_STRING_EQ || FLAG == FLAG_COMPARE_STRING_NE) && TEST == quench_runtime::staged::NO_LINK } {
            debug_assert!(Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).is_some_and(|row| row.jumps_when_false()));
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            let left = r.get(i.b & payload);
            let equal = left.to_bits() == i.mode
                || (left.direct_string_index().is_some()
                    && unsafe { vm(cx) }.equal_to_string_constant(left, Value::from_bits(i.mode)));
            let holds = equal != const { FLAG == FLAG_COMPARE_STRING_NE };
            if !holds {
                resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, view, None))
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
            row_step!(decode OP, FLAG_UNREAD, fields)
        };
        let Some(operation) = decoded else {
            sibling!(cx, general_step_in_lane, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        // A loop's exit writes its result register, so no producer's accumulator carries past it.
        let carried = if const { LaneFields::<OP>::RESULT_A } { Carried::past_result(view) } else { view };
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
        let step = if const { operator_frame_row(LaneFields::<OP>::OPCODE) } {
            let mut operator = operator_frame::<OP, ACC_NONE>(cx, r, ip, view, false);
            compare_form!(operator);
            operator.step::<OP>(operation)
        } else {
            let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
            compare_form!(frame);
            row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation)
        };
        // A Number relation decides a double itself, so no miss sees it: it notes its operand pair where
        // either is no int32 (`note_unless_int32`). A proven, nullish or Boolean instance tests none.
        if const { notes_compare_operands(OP, FLAG) } && !matches!(step, Step::Unresolved) && crate::dispatch_fast::operand_feedback::recorded(cx) {
            let operands = compare_jump_operands::<FLAG>(cx, r, i);
            // SAFETY: the record is this comparison record of the running view.
            unsafe { crate::dispatch_fast::operand_feedback::note_unless_int32(cx, ip, operands, operands.0) };
        }
        match step {
            Step::Control(LaneControl::Edge(Edge::Target)) => {
                if const { TEST != quench_runtime::staged::NO_LINK } {
                    target_run!(cx, r, ip, carried, PREFIX, COPY, TEST)
                } else {
                    resume!(cx, crate::dispatch_fast::take_jump(cx, r, ip, BACKWARD, carried, None))
                }
            }
            // A table's entry is the jump record `k` places after the table record (validation places
            // `entries` of them after it), and the lane jumps from that record.
            Step::Control(LaneControl::Edge(Edge::Entry(k))) => resume!(cx, crate::dispatch_fast::take_jump(cx, r, unsafe { ip.add(1 + k as usize) }, BACKWARD, carried, None)),
            Step::Control(LaneControl::Edge(Edge::Leave)) => unreachable!("a jump leaves no lane run"),
            Step::Control(LaneControl::Resumed(_) | LaneControl::Suspend(_) | LaneControl::Edge(Edge::Transfer)) => unreachable!("a jump transfers no control"),
            Step::Control(LaneControl::Edge(Edge::Following)) | Step::Value(_) => next!(cx, r, following(ip), carried),
            Step::Unresolved => sibling!(cx, const { jump_row_miss::<BACKWARD>(LaneFields::<OP>::OPCODE) }, r, ip, view),
        }
    }
}
