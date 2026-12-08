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
pub(crate) const fn jump_row<const OP: u16>(backward: bool) -> Handler {
    if backward {
        row_jump!(
            OP,
            true,
            FLAG_UNREAD,
            { quench_runtime::staged::NO_LINK },
            { quench_runtime::staged::NO_LINK },
            { quench_runtime::staged::NO_LINK }
        )
    } else {
        row_jump!(
            OP,
            false,
            FLAG_UNREAD,
            { quench_runtime::staged::NO_LINK },
            { quench_runtime::staged::NO_LINK },
            { quench_runtime::staged::NO_LINK }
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
                sibling!(crate::dispatch_fast::loop_jump_miss, r, ip, view)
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
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
            // A register tested against a constant Boolean (`x === true`, `x !== false`): identity decides it (`Comparison::Boolean`).
            if decodes_so && Operand(i.b).kind() == Some(quench_runtime::bytecode::OperandKind::Register)
                && let Some(handler) = constant.and_then(|constant| boolean_jump_row::<BACKWARD>(operator, constant)) {
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
            if decodes_so && formable && let Some(handler) = compare_jump_row::<BACKWARD>(operator, Operand(i.b), right) {
                if let Some(constant) = constant.filter(|_| formed_with_constant(operator, Operand(i.b), right)) {
                    // SAFETY: `ip` is this record of the running view, whose handler changes with it here.
                    unsafe { (*ip.cast_mut()).mode = constant.to_bits() };
                }
                requicken(ip, handler);
                sibling!(handler, r, ip, view)
            }
        }
        // `instanceof` of two registers decides its steady case under the constructor's proof
        // (`Vm::record_instanceof`, which calls nothing) before anything spills; any other case is the
        // plain `instanceof` instance's, which runs the whole decision.
        if const { FLAG == FLAG_COMPARE_INSTANCEOF && TEST == quench_runtime::staged::NO_LINK } {
            let payload = quench_runtime::bytecode::Operand::PAYLOAD_MASK;
            let Some(holds) = unsafe { vm(cx) }.record_instanceof(r.get(i.b & payload), r.get(i.c & payload)) else {
                sibling!(plain_compare_jump::<BACKWARD>(slot_operator(INSTANCEOF_SLOT)), r, ip, view)
            };
            let negate = Operation::<u64, ()>::decode_generic(quench_runtime::staged::Fields::wide(LaneFields::<OP>(i))).is_some_and(|row| row.jumps_when_false());
            if holds != negate {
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
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Names)) } {
            Operation::decode_names(quench_runtime::staged::Fields::wide(fields))
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::Generic)) } {
            Operation::decode_generic(quench_runtime::staged::Fields::wide(fields))
        } else if const { matches!(LaneFields::<OP>::OPCODE.staged(), Some(quench_runtime::bytecode::Decoder::WasmJump)) } {
            Operation::decode_wasm_jump(quench_runtime::staged::Fields::wide(fields))
        } else {
            Operation::decode_flow(fields, quench_runtime::staged::DecodeContext::EMPTY)
        };
        let Some(operation) = decoded else {
            sibling!(general_step_in_lane, r, ip, view)
        };
        let mut stage = Concrete::new(std::ptr::null());
        // A loop's exit writes its result register, so no producer's accumulator carries past it.
        let carried = if const { LaneFields::<OP>::RESULT_A } { Carried::past_result(view) } else { view };
        let mut frame = row_frame::<OP, ACC_NONE, FLAG_UNREAD>(cx, r, ip, i, view);
        // A register-constant form reads its constant from the record (`mode`, set where the record took
        // this instance), not from the program's constants behind a bounds test.
        if const { matches!(compare_operands(FLAG), Some(true)) } {
            frame.reads = frame.reads.with_immediate(Value::from_bits(i.mode));
        }
        // A proven instance's operands are int32s the view's kinds prove (`proven_compare_jump`), which the staged
        // comparison reads untagged, as `operator_row`'s proven forms do.
        if const { proven_compare_flag(FLAG) } { frame.operands_int = true; }
        let step = row_step!(LaneFields::<OP>::OPCODE, &mut stage, &mut frame, operation);
        // A Number relation decides a double itself, so no miss sees it: it notes its operand pair where
        // either is no int32 (`note_unless_int32`). A proven, nullish or Boolean instance tests none.
        if const { notes_compare_operands(OP, FLAG) } && !matches!(step, Step::Unresolved) {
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
            Step::Unresolved => sibling!(const { jump_row_miss::<BACKWARD>(LaneFields::<OP>::OPCODE) }, r, ip, view),
        }
    }
}

view_handler! {
    /// Where a generated row's planned named read misses (`generated_row`'s `property_miss!`): the own
    /// read past its record's hint, which reads through the site's cache and rebinds the hint; a held
    /// read, the site's holder entry. Out of the row's body, so each row instance holds one jump here
    /// rather than this chain at each of its misses.
    #[inline(never)]
    pub(crate) fn property_miss_row<OP: u16, ACC: u8, FLAG: u8>(cx, r, ip, i, view) {
        let cx: *mut LaneContext = row_context::<OP>(cx);
        let script: *mut LaneContext = view.memory.bytes.cast();
        // A local's read past its record's hint: the cached read of its site's tier (`local_field_miss`).
        if const { FLAG == crate::dispatch_fast::LOCAL_FIELD_SITE } {
            sibling!(crate::dispatch_fast::local_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::general_site(FLAG) || crate::dispatch_fast::cached_field_site(FLAG) } {
            // A proxy's read: its `get` trap activates on the lane, as at a getter's site (`read_get_trap`).
            if unsafe { reads_proxy(script, r, i) } {
                sibling!(crate::dispatch_fast::field_define_rows::get_field_getter_miss, r, ip, Carried::script_in(script, view))
            }
        }
        if const { crate::dispatch_fast::general_site(FLAG) } {
            // The general read the host path did not answer: its activation path, as `lane_get_field` made it.
            sibling!(general_step_in_lane, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::sink_site(FLAG) } {
            // The general read and store, which repeats the side-effect-free reads.
            sibling!(crate::dispatch_fast::row_get_field_sink, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::entry_site(FLAG) } {
            // The polymorphic read past its inline entries probes the hash (`row_polymorphic_miss`); the
            // hashed read, the holder's and the inherited walk's take the general read, which moves the record on.
            if const { FLAG == crate::dispatch_fast::POLYMORPHIC_SITE } {
                sibling!(crate::dispatch_fast::row_polymorphic_miss, r, ip, Carried::script_in(script, view))
            }
            if const { FLAG == crate::dispatch_fast::HASHED_SITE } {
                sibling!(general_step_in_lane, r, ip, Carried::script_in(script, view))
            }
            sibling!(crate::dispatch_fast::row_get_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::returning_field_site(FLAG) } {
            // A returning read's stale hint: the returning miss answers and moves the record on.
            by_leaf!(crate::dispatch_fast::returning_leaf(FLAG), |L| sibling!(crate::dispatch_fast::row_returning_field_miss::<L>, r, ip, Carried::script_in(script, view)))
        }
        if const { crate::dispatch_fast::private_field_site(FLAG) } {
            // A method, accessor or missing private field: the general private read.
            sibling!(get_private_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::cached_field_site(FLAG) } {
            // A read the cache does not answer: the general read, which runs the getter.
            sibling!(general_step_in_lane, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::held_site(FLAG) && !crate::dispatch_fast::held_other_site(FLAG) } {
            // A direct object's miss; the read of any other receiver's object part.
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(generated_row!(OP, ACC, crate::dispatch_fast::HELD_OTHER_THIS), r, ip, Carried::script_in(script, view))
            }
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::HELD_OTHER_REGISTER), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::STRING_SITE } {
            sibling!(row_get_field_string_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::NUMBER_SITE } {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::nested_site(FLAG) } {
            // A nested read whose hops the record does not hold (or whose steps miss): the hand
            // read that refreshes the hint from the steps' entries.
            sibling!(get_field_nested_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::own_constant_site(FLAG) } {
            // Another object, or the object was written: the site reads as its tier decides
            // and never holds an own constant again.
            sibling!(crate::dispatch_fast::refuse_own_constant_row, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::length_site(FLAG) } {
            // Another receiver, or a form the row does not read: the general length reads.
            sibling!(crate::dispatch_fast::row_length_other, r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::TYPED_LENGTH_SITE } {
            // A receiver the host read does not answer: an array's or a string's length is the array row's.
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::ARRAY_LENGTH_SITE), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::GEOMETRY_SITE } {
            // A name the view's geometry does not answer (a shadowed or ordinary one): the general read.
            sibling!(general_step_in_lane, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::cell_own_site(FLAG) } {
            // The record moves on as the site's tier decides, which rebinds the hint.
            sibling!(row_get_field_miss, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::getter_site(FLAG) } {
            // The getter's refresh makes the hint, or reads through the getter's activation.
            sibling!(crate::dispatch_fast::getters::row_get_field_getter_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::inherited_site(FLAG) && !crate::dispatch_fast::inherited_other_site(FLAG) } {
            // A direct object's miss; the read of any other receiver's object part.
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_OTHER_THIS), r, ip, Carried::script_in(script, view))
            }
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_OTHER_REGISTER), r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::inherited_other_site(FLAG) } {
            // The inherited chain walk (`INHERITED_WALK_SITE`) answers what the record's hint did not.
            sibling!(generated_row!(OP, ACC, crate::dispatch_fast::INHERITED_WALK_SITE), r, ip, Carried::script_in(script, view))
        }
        if const { FLAG == crate::dispatch_fast::HELD_CELL_REGISTER } {
            sibling!(row_get_field_holder_cell_refresh, r, ip, Carried::script_in(script, view))
        }
        if const { crate::dispatch_fast::held_other_site(FLAG) } {
            if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
                sibling!(row_get_field_holder_refresh::<true>, r, ip, Carried::script_in(script, view))
            }
            sibling!(row_get_field_holder_refresh::<false>, r, ip, Carried::script_in(script, view))
        }
        if (const { crate::dispatch_fast::own_site_this(FLAG) } || (const { crate::dispatch_fast::runtime_base(FLAG) } && i.b == quench_runtime::bytecode::FieldBase::THIS.0)) {
            sibling!(row_get_field_own_refresh::<true, true>, r, ip, Carried::script_in(script, view))
        }
        sibling!(row_get_field_own_refresh::<false, true>, r, ip, Carried::script_in(script, view))
    }
}

/// Whether the base of the `GetField` record `i`, `this` or a register of `r`, is a proxy.
///
/// # Safety
/// `cx` is the running lane's script context and `r` its registers.
unsafe fn reads_proxy(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> bool {
    let base = unsafe { crate::dispatch_fast::field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b)) };
    base.is_some_and(|base| unsafe { vm(cx) }.proxy_parts(base).is_some())
}
