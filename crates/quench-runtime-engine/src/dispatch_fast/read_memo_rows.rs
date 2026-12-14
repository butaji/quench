//! Read memo rows: the memoized read handlers and the lane handler table entries.

use super::native_calls::in_place_site;
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_native::{InPlaceCall, step_in_place_call_of};

/// Slots of the read memo table (`LaneStack::resolved.read_memos`): it bounds the table's memory, and a
/// table that fills starts again empty, so the sites that read since make their memos again.
pub(super) const READ_MEMOS: usize = 4096;

/// The value a memo answers the call at `ip` with (`MemoLane`), or `None` after the site requickens
/// to the full form.
fn memo_call_value<const SHAPE: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction) -> Option<Value> {
    // The callee admitted against the memo's, then its steps; a returning call writes its own
    // register before it completes.
    let site = InPlaceCall { result: i.a & quench_runtime::bytecode::REGISTER_MASK, ..in_place_site(i) };
    let registers = r.0.expose_provenance() as u64;
    let value = unsafe { MemoLane::<SHAPE>::at(cx, r, i) }.and_then(|mut body| {
        let identity = body.held.callee.to_bits();
        step_in_place_call_of(&mut Concrete::new(std::ptr::null()), &mut body, registers, identity, site, ())
    });
    let value = value.map(Value::from_bits);
    if value.is_none() {
        requicken(cx, ip, call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>(), rewrite::Rule::Widen);
    }
    value
}

/// The resumption of a memo's `value` at `ip`: the record after the call, or the activation's return of it.
fn memo_call_resumed(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried, value: Value) -> Resumed {
    if !i.returns_from_frame() {
        return Resumed::At(r, following(ip), Carried::script_in(cx, view));
    }
    return_value_resumed::<NOT_LEAF>(cx, ip, value)
}

miss_projection! {
    /// `script_call_full_miss` at a site whose read call made a memo (`memoize_read_in_lane`): the
    /// memo's hits, of its shape `SHAPE` (`MemoRead::shape`), answer the call as the read
    /// target's would. A call the memo does not answer takes the full form, which the site
    /// then keeps; a run that admits no read call (`returning_call_admitted`) takes it
    /// once.
    pub(super) fn script_call_memo_miss<SHAPE: u8>(cx, r, ip, i, view) chain [
        let returns = i.returns_from_frame();
        // A run that admits no read call leaves the memo to the next.
        when !unsafe { (*cx).script_calls } || (returns && !returning_call_admitted(cx)) => sibling!(script_call_full_miss);
        let Some(value) = memo_call_value::<SHAPE>(cx, r, ip, i), else sibling!(script_call_full_miss);
        resume memo_call_resumed(cx, r, ip, i, view, value)
    ]
}

script_handler! {
    /// A value record that returns its result from the frame (`returning_kind`): the value
    /// as the record's own handler computes it, then the activation's completion, or the VM
    /// frame's return of it from the general loop (`frame_return`). A value the
    /// handler does not compute takes the record's general step, which completes the activation
    /// with it as well (`general_step`).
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
                            polymorphic_read(cx, vm, code, ip, object).map(|(value, _)| value)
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
                    let Some(value) = nested_hit_in_lane(cx, r, ip, i) else {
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
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        lane_return_value!(cx, ip, value, LEAF)
    }
}

miss_projection! {
    /// The miss of a returning constant-right `Binary` of relational operator `OP`
    /// (`relation_operators`), whose Number row declined the pair (`lst === null` of a list):
    /// its relation plan (`Vm::relation_without_guest`) decides it with no guest code and the activation completes in the
    /// lane, as the branching rows decide theirs; a pair it leaves (a relation that converts)
    /// takes the general step.
    pub(super) fn returning_relation_miss<OP: u32, LEAF: u8>(cx, r, ip, i, view)
        => let Some(holds) = unsafe { vm(cx) }.relation_without_guest(OP, r.get(i.b), i.constant()).map(|holds| if holds { Value::TRUE } else { Value::FALSE }), return LEAF
}

miss_projection! {
    /// A returning `GetField`'s first run: a single read that names neither `name` nor
    /// `length` (`Vm::reads_function_info`) takes `RETURNING_FIELD_OWN`; any other keeps
    /// `RETURNING_FIELD`, whose cached read prepares them. Every kind keeps the record's leaf
    /// form (`LEAF`, `LaneView::specialize_leaf_returns`).
    #[inline(never)]
    pub(super) fn row_returning_field_first<LEAF: u8>(cx, r, ip, i, view)
        let handler = returning_field_first_kind::<LEAF>(unsafe { vm(cx) }, unsafe { &*(*cx).code }, i);
        => requicken handler, rewrite::Rule::Quicken
}

/// The row a returning field read's miss moves its record to (`None`: it keeps its own).
fn returning_field_row<const LEAF: u8>(cx: *mut LaneContext, r: Registers, i: &LaneInstruction) -> Option<LaneRow> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // The single-entry tiers read the object records alone; a receiver in a heap cell
    // keeps the general cached read.
    let cell_receiver = unsafe { single_field_base_in_lane(cx, r, i.b) }
        .is_some_and(|object| object.direct_object_index().is_none());
    match field_site_tier_in_lane(unsafe { vm(cx) }, code, i) {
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
    }
}

/// A miss of a single-entry returning read (`RETURNING_FIELD_OWN`, `_HOLDER`, `_INHERITED`): its
/// record moves to the kind its site's tier calls for (`field_site_tier_in_lane`), as
/// `row_get_field_miss` moves a plain read; the read itself takes `RETURNING_FIELD`.
fn returning_field_miss_resumed<const LEAF: u8>(cx: *mut LaneContext, r: Registers, ip: Ip, i: &LaneInstruction, view: Carried) -> Resumed {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    // The row's own hint is stale: the primary own entry answers as the single-entry kind did,
    // and a direct object's hit rebinds the hint the row reads.
    if let Some(object) = unsafe { single_field_base_in_lane(cx, r, i.b) } {
        let vm = unsafe { vm(cx) };
        if let Some(value) = vm.primary_own_field_hit(code, object, i.c) {
            if object.direct_object_index().is_some() {
                // The row compares layout ids (`form_hint`), not the entry's exact shape.
                set_field_hint(cx, ip, vm.form_hint(vm.field_cache_entry(i.c), object));
            }
            return return_value_resumed::<LEAF>(cx, ip, value);
        }
    }
    if let Some(handler) = returning_field_row::<LEAF>(cx, r, i) {
        requicken(cx, ip, handler, rewrite::Rule::Quicken);
    }
    general_step(cx, r, ip, Carried::script_in(cx, view))
}

/// `lane_return_value!` as a resumption: the value completes its activation, which the lane continues
/// at (`lane_return_one_op`, `complete_past_op_in_lane`, or the general return).
fn return_value_resumed<const LEAF: u8>(cx: *mut LaneContext, ip: Ip, value: Value) -> Resumed {
    let window = Registers(unsafe { vm(cx) }.lane_stack.plain.registers.get());
    if let Some((registers, next)) = crate::dispatch_fast::lane_return_one_op::<LEAF>(cx, window, value) {
        return Resumed::At(registers, next, Carried {
            memory: MemoryView::script(cx),
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::of(Value::UNDEFINED),
        });
    }
    match crate::dispatch_fast::complete_past_op_in_lane::<LEAF>(cx, value) {
        Some(resumed) => resumed,
        None => crate::dispatch_fast::return_value_general_in_lane(cx, ip, value),
    }
}

miss_projection! {
    /// A miss of a single-entry returning read (`RETURNING_FIELD_OWN`, `_HOLDER`,
    /// `_INHERITED`): the record moves to the kind its site's tier calls for
    /// (`field_site_tier_in_lane`), as `row_get_field_miss` moves a plain read; the read itself
    /// takes `RETURNING_FIELD`.
    #[inline(never)]
    pub(super) fn row_returning_field_miss<LEAF: u8>(cx, r, ip, i, view) chain [
        resume returning_field_miss_resumed::<LEAF>(cx, r, ip, i, view)
    ]
}

miss_projection! {
    /// The frame call row's miss (`CallForm::frame`): a record its row does not admit (a forwarding
    /// or listed call) leaves the lane, its record resolving anew.
    pub(super) fn script_call_frame_miss<>(cx, r, ip, i, view) chain [
        step requicken(cx, ip, script_call_handler(i.imm()), rewrite::Rule::Widen);
        exit
    ]
}

/// A lane opcode's handler, and whether that handler is an accumulator
/// producer: whenever it falls through to the next record, it has written
/// its result register and carries the written value into that record.
#[derive(Clone, Copy)]
pub(crate) struct LaneHandler {
    pub(super) handler: LaneRow,
    pub(super) produces: bool,
}

impl LaneHandler {
    pub(super) const fn producer(handler: LaneRow) -> Option<Self> {
        Some(Self {
            handler,
            produces: true,
        })
    }
}
