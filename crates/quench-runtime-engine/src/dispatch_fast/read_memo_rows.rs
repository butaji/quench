//! Read memo rows: the memoized read handlers and the lane handler table entries.

use super::*;

/// Slots of the read memo table (`LaneStack::resolved.read_memos`): it bounds the table's memory, and a
/// table that fills starts again empty, so the sites that read since make their memos again.
pub(super) const READ_MEMOS: usize = 4096;

script_handler! {
    /// `script_call_full_miss` at a site whose read call made a memo (`memoize_read_in_lane`): the
    /// memo's hits, of its shape `SHAPE` (`MemoRead::shape`), answer the call as the read
    /// target's would. A call the memo does not answer takes the full form, which the site
    /// then keeps; a run that admits no read call (`returning_call_admitted`) takes it
    /// once.
    pub(super) fn script_call_memo_miss<SHAPE: u8>(cx, r, ip, i, view) {
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        // A run that admits no read call leaves the memo to the next.
        if !unsafe { (*cx).script_calls } || (returns && !returning_call_admitted(cx)) {
            sibling!(script_call_full_miss, r, ip, Carried::script_in(cx, view))
        }
        let Some(value) = (unsafe { memo_read_in_lane::<SHAPE>(cx, r, i) }) else {
            requicken(ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>());
            sibling!(script_call_full_miss, r, ip, Carried::script_in(cx, view))
        };
        if !returns {
            r.set(i.a, value);
            next!(cx, r, following(ip), Carried::script_in(cx, view))
        }
        lane_return_value!(cx, ip, value)
    }
}

script_handler! {
    /// A value record that returns its result from the frame (`returning_kind`): the value
    /// as the record's own handler computes it, then the activation's completion, or the VM
    /// frame's return of it from the general loop (`frame_return`). A value the
    /// handler does not compute takes the general path.
    pub(super) fn returning_miss<KIND: u8, LEAF: u8>(cx, r, ip, i, view) {
        let value = unsafe {
            match KIND {
                RETURNING_FIELD_OWN
                | RETURNING_FIELD_POLYMORPHIC
                | RETURNING_FIELD_HOLDER
                | RETURNING_FIELD_INHERITED => {
                    let code = &*(*cx).code;
                    let vm = vm(cx);
                    let value = single_field_base_in_lane(cx, r, i.b).and_then(|object| {
                        if KIND == RETURNING_FIELD_POLYMORPHIC {
                            polymorphic_read(vm, code, ip, object).map(|(value, _)| value)
                        } else {
                            returning_field_hit::<KIND>(vm, code, object, i.c)
                        }
                    });
                    let Some(value) = value else {
                        if KIND == RETURNING_FIELD_POLYMORPHIC {
                            sibling!(returning_miss::<RETURNING_FIELD, LEAF>, r, ip, Carried::script_in(cx, view))
                        }
                        sibling!(row_returning_field_miss::<LEAF>, r, ip, Carried::script_in(cx, view))
                    };
                    Some(value)
                }
                RETURNING_FIELD_PRIVATE => {
                    let code = &*(*cx).code;
                    let value = field_base_in_lane(cx, r, quench_runtime::bytecode::FieldBase(i.b))
                        .and_then(|object| lane_frame::LaneFrame::<ACC_NONE>::private_value(cx, ip.addr(), code, object, i.imm()));
                    let Some(value) = value else {
                        sibling!(returning_miss::<RETURNING_FIELD, LEAF>, r, ip, Carried::script_in(cx, view))
                    };
                    Some(value)
                }
                RETURNING_FIELD_NESTED => {
                    let Some(value) = lane_nested_value(cx, r, ip, i) else {
                        sibling!(returning_miss::<RETURNING_FIELD, LEAF>, r, ip, Carried::script_in(cx, view))
                    };
                    Some(value)
                }
                // A read that meets its site's getter activates it, as `lane_get_field`
                // does: the record returns from the frame, so the getter's completion
                // completes this activation too (`complete_activation_in_lane`).
                RETURNING_FIELD_GETTER => {
                    return match getter_activation_in_lane(cx, r, ip, i) {
                        Ok((registers, base)) => next!(cx, registers, base, Carried::script(cx)),
                        // A native getter that raised is not called again: the general path raises it.
                        Err(next) if (vm(cx)).lane.completion.is_raised() => next,
                        Err(_) => sibling!(returning_miss::<RETURNING_FIELD, LEAF>, r, ip, Carried::script(cx)),
                    };
                }
                RETURNING_FIELD => match field_value_in_lane(cx, r, i) {
                    Some(value) => Some(value),
                    None => {
                        return match getter_activation_in_lane(cx, r, ip, i) {
                            Ok((registers, base)) => next!(cx, registers, base, Carried::script_in(cx, view)),
                            Err(next) => next,
                        };
                    }
                },
                // An operation the lane's values decline is made in place; a raise goes on
                // where `unwound_in_place` unwound it.
                RETURNING_UNARY | RETURNING_BINARY => {
                    let unary = KIND == RETURNING_UNARY;
                    let own = if unary { unary_value(cx, r, i) } else { returning_binary_value_in_lane(cx, r, i) };
                    match own.map(Ok).unwrap_or_else(|| operation_in_place(cx, ip, r, i, unary)) {
                        Ok(value) => Some(value),
                        Err(next) => return next,
                    }
                }
                RETURNING_OBJECT => Some(object_pair_in_lane(cx, r, i.imm(), [i.b, i.c])),
                RETURNING_OBJECT_LITERAL => Some(object_literal_value_in_lane(cx, r, i.imm(), literal_window_in_lane(i))),
                _ => literal_value_in_lane(cx, r, i),
            }
        };
        let Some(value) = value else {
            return exit(ip);
        };
        lane_return_value!(cx, ip, value, LEAF)
    }
}

script_handler! {
    /// A returning `Binary` of arithmetic operator `OP` on a register and a register or, where
    /// `CONSTANT`, a constant, resolved when the view was derived
    /// (`specialize_register_operands`) as `lane_operator` resolves a non-returning one: two
    /// integers decide it here with no dispatch on the operator, any other operands take
    /// `returning_operator_other_in_lane`.
    pub(super) fn returning_operator_miss<OP: u32, CONSTANT: bool, LEAF: u8>(cx, r, ip, i, view) {
        let right = if CONSTANT { i.constant() } else { r.get(i.c) };
        let Some(value) = quench_runtime::vm::operations::integer_operator::<OP>(r.get(i.b), right) else {
            sibling!(returning_operator_other_in_lane::<OP, CONSTANT, LEAF>, r, ip, Carried::script_in(cx, view))
        };
        lane_return_value!(cx, ip, value, LEAF)
    }
}

script_handler! {
    /// The miss of a returning constant-right `Binary` of relational operator `OP`
    /// (`relation_operators`), whose Number row declined the pair (`lst === null` of a list):
    /// `comparison_decision` decides it with no guest code and the activation completes in the
    /// lane, as the branching rows decide theirs; a pair it leaves (a relation that converts)
    /// takes the general step.
    pub(super) fn returning_relation_miss<OP: u32, LEAF: u8>(cx, r, ip, i, view) {
        let Some(holds) = vm_steps::comparison_decision(unsafe { vm(cx) }, OP, r.get(i.b), i.constant()) else {
            sibling!(general_step_in_lane, r, ip, Carried::script_in(cx, view))
        };
        lane_return_value!(cx, ip, if holds { Value::TRUE } else { Value::FALSE }, LEAF)
    }
}

script_handler! {
    /// `returning_operator_miss` of operands other than two integers: other Numbers, then the
    /// concatenation and BigInt values `returning_binary_value_in_lane` decides; any other takes the
    /// general path. Out of line, so the integer case keeps few values live.
    #[inline(never)]
    pub(super) fn returning_operator_other_in_lane<OP: u32, CONSTANT: bool, LEAF: u8>(cx, r, ip, i, view) {
        let (left, right) = (r.get(i.b), if CONSTANT { i.constant() } else { r.get(i.c) });
        let value = quench_runtime::vm::operations::number_value_operator::<OP>(left, right)
            .or_else(|| (OP == quench_runtime::vm::operations::ADDITION).then(|| concat_value(cx, left, right)).flatten())
            .or_else(|| bigint_value(cx, OP, left, right));
        let Some(value) = value else {
            return exit(ip);
        };
        lane_return_value!(cx, ip, value, LEAF)
    }
}

script_handler! {
    /// A returning `GetField`'s first run: a single read that names neither `name` nor
    /// `length` (`Vm::reads_function_info`) takes `RETURNING_FIELD_OWN`; any other keeps
    /// `RETURNING_FIELD`, whose cached read prepares them. Every kind keeps the record's leaf
    /// form (`LEAF`, `LaneView::specialize_leaf_returns`).
    #[inline(never)]
    pub(super) fn row_returning_field_first<LEAF: u8>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let handler = returning_field_first_kind::<LEAF>(unsafe { vm(cx) }, unsafe { &*(*cx).code }, i);
        requicken(ip, handler);
        sibling!(handler, r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A miss of a single-entry returning read (`RETURNING_FIELD_OWN`, `_HOLDER`,
    /// `_INHERITED`): the record moves to the kind its site's tier calls for
    /// (`field_site_tier_in_lane`), as `row_get_field_miss` moves a plain read; the read itself
    /// takes `RETURNING_FIELD`.
    #[inline(never)]
    pub(super) fn row_returning_field_miss<LEAF: u8>(cx, r, ip, i, view) {
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        // The row's own hint is stale: the primary own entry answers as the single-entry kind did,
        // and a direct object's hit rebinds the hint the row reads.
        if let Some(object) = unsafe { single_field_base_in_lane(cx, r, i.b) } {
            let vm = unsafe { vm(cx) };
            if let Some(value) = vm.primary_own_field_hit(code, object, i.c) {
                if object.direct_object_index().is_some() {
                    // The row compares layout ids (`form_hint`), not the entry's exact shape.
                    set_field_hint(ip, vm.form_hint(vm.field_cache_entry(i.c), object));
                }
                lane_return_value!(cx, ip, value, LEAF);
            }
        }
        // The single-entry tiers read the object records alone; a receiver in a heap cell
        // keeps the general cached read.
        let cell_receiver = unsafe { single_field_base_in_lane(cx, r, i.b) }
            .is_some_and(|object| object.direct_object_index().is_none());
        let handler: Option<Handler> = match field_site_tier_in_lane(unsafe { vm(cx) }, code, i) {
            // A local base has no single-base kind (`is_single_field_base`).
            tier if tier != FieldSiteTier::Nested && !is_single_field_base(i.b) => {
                Some(field_return_row::<LEAF>(RETURNING_FIELD))
            }
            FieldSiteTier::Own | FieldSiteTier::Holder | FieldSiteTier::Inherited if cell_receiver => {
                Some(field_return_row::<LEAF>(RETURNING_FIELD))
            }
            FieldSiteTier::Nested => Some(field_return_row::<LEAF>(RETURNING_FIELD_NESTED)),
            FieldSiteTier::General => Some(field_return_row::<LEAF>(RETURNING_FIELD)),
            FieldSiteTier::Getter => Some(field_return_row::<LEAF>(RETURNING_FIELD_GETTER)),
            FieldSiteTier::Polymorphic => Some(field_return_row::<LEAF>(RETURNING_FIELD_POLYMORPHIC)),
            FieldSiteTier::Holder => Some(field_return_row::<LEAF>(RETURNING_FIELD_HOLDER)),
            FieldSiteTier::Inherited => Some(field_return_row::<LEAF>(RETURNING_FIELD_INHERITED)),
            FieldSiteTier::Own => None,
        };
        if let Some(handler) = handler {
            requicken(ip, handler);
        }
        sibling!(returning_miss::<RETURNING_FIELD, LEAF>, r, ip, Carried::script_in(cx, view))
    }
}

script_handler! {
    /// A JavaScript `Call` of a user function that needs a VM frame (no frameless target,
    /// `Vm::resolve_script_call_target`): the frame and pending call the general loop's
    /// in-loop call makes (`Vm::push_in_loop_call`), entered in place. Lane activations become
    /// frames first, as leaving the lane would make them (`materialize_lane_activations`).
    /// Any other call takes the general path, and the record resolves anew on its next run.
    #[inline(never)]
    pub(super) fn frame_call_in_lane<>(cx, r, ip, i, view) {
        let vm = unsafe { vm(cx) };
        // SAFETY: the context's program outlives the lane run.
        let code = unsafe { &*(*cx).code };
        let callee = r.get(i.b);
        let returns = i.a & quench_runtime::bytecode::RETURN_REGISTER != 0;
        let target = vm.in_loop_call_target(code, callee);
        let admitted = |target: &(ProgramId, u32, Value)| {
            // SAFETY: the context outlives the lane run.
            let script_calls = unsafe { (*cx).script_calls };
            script_calls && (!returns || returning_call_admitted(cx))
        };
        let Some(target) = target.filter(admitted) else {
            if let Some(resumed) = start_async_call_in_lane(cx, r, ip, i, callee)
                .or_else(|| generator_windows::start_called_generator(cx, r, ip, i, callee))
            {
                resume!(cx, resumed)
            }
            requicken(ip, script_call_handler(i.imm()));
            return exit(ip);
        };
        resume!(cx, push_frame_call_in_lane(cx, r, ip, i, target, callee, r.get(i.c), FrameCallArguments::Window(0)))
    }
}

/// A lane opcode's handler, and whether that handler is an accumulator
/// producer: whenever it falls through to the next record, it has written
/// its result register and carries the written value into that record.
#[derive(Clone, Copy)]
pub(crate) struct LaneHandler {
    pub(super) handler: Handler,
    pub(super) produces: bool,
}

impl LaneHandler {
    pub(super) const fn producer(handler: Handler) -> Option<Self> {
        Some(Self {
            handler,
            produces: true,
        })
    }
}
