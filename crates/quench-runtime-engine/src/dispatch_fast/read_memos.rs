//! dispatch_fast: read memos.
#![allow(unused_imports)]
use super::*;

/// The value a frameless read target (`CallEntry::reads`, `CallEntry::ForwardsRead`)
/// returns for a call passing `arguments.get(k)` as parameter `k` (`None` where not passed) on
/// `this`, where the reads its records have quickened to hit. Answering it at the call
/// leaves nothing for an activation to observe: each hit runs no guest code and allocates
/// nothing. `None` for any other record state or a miss, which the call activates to run.
///
/// # Safety
/// `cx` is the running lane's context and `target` a target of its program.
#[inline(always)]
pub(super) unsafe fn call_read_in_lane(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    // SAFETY: the context's program outlives the lane run.
    let (vm, code) = unsafe { (vm(cx), &*(*cx).code) };
    // A forwarding body's answer is its method's leaf read on the field it reads, so both
    // kinds reach one leaf read, which the call handler then holds once.
    let (target, arguments, this) = if target.entry == CallEntry::ForwardsRead {
        // SAFETY: as for `ForwardRead::of`.
        let (callee, receiver) =
            unsafe { ForwardRead::of(target) }?.method(vm, code, arguments, this)?;
        // SAFETY: as `Vm::script_call_entry`; a read resolves no target and collects nothing.
        let inner = unsafe { &*vm.script_call_entry(callee)? };
        if !inner.entry.reads() {
            return None;
        }
        let inner_this = direct_call_this_in_lane(vm, inner, receiver)?;
        // The call passes the parameters in order, so its argument `k` is parameter `k`.
        (inner, arguments.within(target.params), inner_this)
    } else {
        (target, arguments, this)
    };
    match target.entry {
        // The receiver the call binds (`direct_call_this_in_lane`), which is what it returns.
        CallEntry::ReadsThis => Some(this),
        // SAFETY: a capture-read target of the running program.
        CallEntry::ReadsCapture => unsafe { read_capture_in_lane(vm, target) },
        // SAFETY: as for `LeafRead::of`.
        _ => unsafe { LeafRead::of(target) }?.run(vm, code, arguments, this),  // AUDIT(TOD-2538 #55) open work order (do it, then delete this comment; never delete it unfixed): read the leaf class stored in ScriptCallTarget at link time instead of calling LeafRead::of, which scans 18 handler pointers per call.
    }
}

/// The capture a `CallEntry::ReadsCapture` target's closure environment holds, read as its
/// frameless activation's `LoadCapture` would (`load_capture_walk_miss`); an uninitialized
/// binding misses.
///
/// # Safety
/// `target` is a `CallEntry::ReadsCapture` target of the running program, whose view holds
/// its `LoadCapture` record first.
#[inline(never)]
pub(super) unsafe fn read_capture_in_lane(vm: &mut Vm, target: &ScriptCallTarget) -> Option<Value> {
    // SAFETY: the program store keeps a derived view alive with its program.
    let imm = unsafe { &*(*target.view).records() }.imm();
    let (depth, slot) = (
        ImmediateLayout::capture_depth(imm),
        ImmediateLayout::capture_slot(imm),
    );
    let slots = capture_reads(target.capture);
    if depth == 0 && !slots.is_null() {
        // SAFETY: as `ScriptCallTarget::capture`.
        return unsafe {
            quench_runtime::tier_surface::EnvironmentSlots::read_storage(slots, slot)
        };
    }
    let (slots, root) = vm.walked_capture_slots(target.env, false, depth)?;
    // SAFETY: as `Vm::walked_capture_slots`; no collection runs in the lane.
    vm.owned_capture(unsafe { &*slots }, root, slot)
}

/// The values a call that a read answers passed (`call_read_in_lane`): parameter `k` is the
/// call window's register `base + k` while `k < passed`, else unpassed. A concrete value,
/// not a closure, so the reads it feeds are one copy whatever forwarded them.
/// `call_read_in_lane` of the call at `site`, memoized when it answers (`note_read_in_lane`). Out
/// of line: the read's calls take stack temporaries, which a handler inlining them would hold
/// on its common path.
///
/// # Safety
/// As `call_read_in_lane`.
#[inline(never)]
pub(super) unsafe fn answered_call_in_lane(
    cx: *mut LaneContext,
    site: Ip,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    // SAFETY: the caller's contract.
    let value = unsafe { read_answer_in_lane(cx, target, arguments, this) };
    // A mutating operation must never enter the pure read memo.
    if value.is_some() && target.entry != CallEntry::AppendsCapture {
        note_read_in_lane(cx, site, target, arguments, this);
    }
    value
}

/// The value `target`'s read answers a call with, or what a capture append returns, without the
/// site's memo: what a call whose record has no memo form (a method call's) is answered by.
///
/// # Safety
/// As `call_read_in_lane`.
#[inline(always)]
pub(super) unsafe fn read_answer_in_lane(
    cx: *mut LaneContext,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    if target.entry == CallEntry::AppendsCapture {
        return unsafe { capture_append::run(cx, target, arguments) };
    }
    unsafe { call_read_in_lane(cx, target, arguments, this) }
}

/// Every bound own-field read (`own_formed_handler`), of `this` and of a register.  // AUDIT(TOD-2538 #55) open work order (do it, then delete this comment; never delete it unfixed): classify each bound handler once at link time into the class stored in ScriptCallTarget; delete this per-call scan.
pub(super) fn own_bound_handlers() -> [*const (); OWN_FORMS.len() + OWN_FORMS.len()] {
    if cfg!(not(feature = "jit")) {
        return [std::ptr::null(); OWN_FORMS.len() + OWN_FORMS.len()];
    }
    macro_rules! row {
        ($site:expr) => {
            generated_row!(FIELD_LEAF_READ, ACC_NONE, $site) as *const ()
        };
    }
    own_sites!(row)
}

/// A memo leaf's first step (`MemoLeaf::run`): `field` of the object `base` names, read
/// from `this`'s record where the caller holds it (a forwarding body's receiver, already
/// proven a direct object).
#[inline(always)]
pub(super) fn memo_first_step(
    vm: &Vm,
    field: quench_runtime::vm::FieldCache,
    base: u16,
    arguments: ReadArguments,
    this: Value,
    this_record: Option<&quench_runtime::tier_surface::Object>,
) -> Option<Value> {
    match this_record {
        Some(record) if base == quench_runtime::bytecode::FieldBase::THIS.0 => {
            vm.record_field_formed_hit_in(field, record)
        }
        _ => vm.record_field_formed_hit(
            field,
            read_base_in_lane(quench_runtime::bytecode::FieldBase(base), arguments, this)?,
        ),
    }
}

/// The `script_call_memo_miss` instantiation of memo shape `shape` (`MemoRead::shape`).
pub(super) fn script_call_memo_handler(shape: u8) -> Handler {
    const _: () = assert!(MEMO_NESTED < MEMO_FORWARD);
    macro_rules! shapes {
        ($($shape:expr),*) => {
            match shape {
                $(shape if shape == $shape => protocol_handler::<{ quench_runtime::bytecode::CALL_ROW as u16 }, ACC_NONE, { protocol_family::FRAME_CALL | ($shape as u16) }>(),)*
                _ => unreachable!("a memo shape is a leaf step, forwarded or not"),
            }
        };
    }
    shapes!(
        MEMO_FIELD,
        MEMO_ELEMENT,
        MEMO_LENGTH,
        MEMO_NESTED,
        MEMO_FORWARD | MEMO_FIELD,
        MEMO_FORWARD | MEMO_ELEMENT,
        MEMO_FORWARD | MEMO_LENGTH,
        MEMO_FORWARD | MEMO_NESTED
    )
}

/// The memo the call record `site` made, in the slot it names (`CallOperand::memo`); `None`
/// before its first, or once the table refilled and gave the slot to another site.
#[inline(always)]
pub(super) fn site_read_memo<'a>(
    memos: &'a [ReadMemo],
    site: &LaneInstruction,
) -> Option<&'a ReadMemo> {
    // SAFETY: a memo's site is a call record (`Op::makes_script_call`), whose operand is `call`.
    let slot = unsafe { site.operand.call.memo };
    memos
        .get(slot as usize)
        .filter(|held| std::ptr::eq(held.site, site))
}

/// Records `target`'s read at the call record `site` (`memoize_read_in_lane`) unless the site's
/// own memo of this generation missed, which keeps the full form until the generation ends.
#[inline(always)]
pub(super) fn note_read_in_lane(
    cx: *mut LaneContext,
    site: Ip,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) {
    let stack = unsafe { &vm(cx).lane_stack };
    // SAFETY: `site` is a call record of the running view.
    if site_read_memo(&stack.read_memos, unsafe { &*site })
        .is_none_or(|held| held.admission.generation() != stack.generation)
    {
        memoize_read_in_lane(cx, site, target, arguments, this);
    }
}

/// The memo of the read `target` just answered at `site` for `arguments` and `this`, and the
/// site's memo form (`script_call_memo_miss`); nothing for an arrow's own `this`, which the
/// memo does not hold, or a read whose records no longer hit.
#[cold]
#[inline(never)]
pub(super) fn memoize_read_in_lane(
    cx: *mut LaneContext,
    site: Ip,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) {
    // SAFETY: the context's program outlives the lane run.
    let (vm, code) = unsafe { (vm(cx), &*(*cx).code) };
    // The memo answers the site from now on, so no call of it links its record: its record
    // names the callee for the bodies that inline it (`site_targets_in_lane`).
    // SAFETY: `site` is a record of the running view.
    vm.note_site_callee(
        unsafe { &(*site).call_link },
        crate::compiled::CallTarget {
            callee: crate::compiled::CalleeBinding::Identity(target.callee),
            function: target.function,
        },
    );
    if target.this_binding == ThisBinding::Lexical {
        return;
    }
    let read = if target.entry == CallEntry::ForwardsRead {
        // SAFETY: as for `ForwardRead::of`.
        let Some(forward) = (unsafe { ForwardRead::of(target) }) else {
            return;
        };
        let Some((method, _)) = forward.method(vm, code, arguments, this) else {
            return;
        };
        // SAFETY: as `Vm::script_call_entry`; nothing here resolves a target or collects.
        let Some(inner) = vm.script_call_entry(method).map(|inner| unsafe { &*inner }) else {
            return;
        };
        if !inner.entry.reads() || inner.this_binding == ThisBinding::Lexical {
            return;
        }
        // SAFETY: as for `LeafRead::of`.
        let Some(read) = (unsafe { LeafRead::of(inner) }) else {
            return;
        };
        let entry = |hit: FieldHit| match hit {
            FieldHit::Own(cache) | FieldHit::Holder(cache) => vm.field_cache_entry(cache),
        };
        let Some(leaf) = MemoLeaf::of(vm, code, read) else {
            return;
        };
        // The steps as whole-word compares of the objects this call read (`MemoLeaf::formed`).
        let (field, method_field) = (entry(forward.field), entry(forward.method));
        let base = read_base_in_lane(
            quench_runtime::bytecode::FieldBase(forward.base),
            arguments,
            this,
        );
        let receiver = base.and_then(|base| vm.record_field_entry_hit(field, base));
        let read = match receiver
            .and_then(|receiver| receiver_this_in_lane(vm, inner.this_binding, receiver))
        {
            Some(method_this) => leaf.formed(vm, arguments.within(target.params), method_this),
            None => leaf,
        };
        MemoRead::Forward {
            base: forward.base,
            field: base.map_or(field, |base| vm.formed_entry(field, base)),
            method_field: receiver.map_or(method_field, |receiver| {
                vm.formed_entry(method_field, receiver)
            }),
            params: target.params,
            method,
            read,
        }
    } else {
        // SAFETY: as for `LeafRead::of`.
        let Some(read) = (unsafe { LeafRead::of(target) }) else {
            return;
        };
        match MemoLeaf::of(vm, code, read) {
            Some(read) => MemoRead::Leaf(read.formed(vm, arguments, this)),
            None => return,
        }
    };
    let handler = script_call_memo_handler(read.shape());
    let memo = ReadMemo {
        site,
        callee: target.callee,
        admission: vm.lane_stack.current_admission(),
        this_binding: target.this_binding,
        read,
    };
    let memos = &mut vm.lane_stack.read_memos;
    // SAFETY: `site` is a call record (`Op::makes_script_call`) of the running view, whose operand is
    // `call`, written as `requicken` writes it.
    unsafe {
        if site_read_memo(memos, &*site).is_some() {
            memos[(*site).operand.call.memo as usize] = memo;
        } else {
            if memos.len() == READ_MEMOS {
                memos.clear();
            }
            (*site.cast_mut()).operand.call.memo = memos.len() as u32;
            memos.push(memo);
        }
    }
    requicken(site, handler);
}

/// The value the memo of the call record `i` answers its call with (`ReadMemo`); `None`
/// where the memo is another site's or stale, the call is another callee's or a construction's
/// (`constructing_in_lane`), or a hit misses.
///
/// # Safety
/// `cx` is the running lane's context and `i` its call record.
#[inline(always)]
pub(super) unsafe fn memo_read_in_lane<const SHAPE: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<Value> {
    let vm: &Vm = unsafe { vm(cx) };
    let callee = r.get(i.b);
    let held = site_read_memo(&vm.lane_stack.read_memos, i)?;
    if held.callee != callee
        // A pending construction refuses every memo (`LaneStack::set_refused`).
        || held.admission != vm.lane_stack.admission
    {
        return None;
    }
    // A memo's steps read `this` only as a field base, which hits on a direct object alone: the
    // receiver binds itself then (`receiver_this_in_lane`), and any other receiver, whatever it
    // binds, misses the step as its binding would, so the receiver stands for `this` untested.
    if held.this_binding == ThisBinding::Lexical {
        return None;
    }
    let this = r.get(i.c);
    let arguments = ReadArguments {
        registers: r,
        base: ImmediateLayout::call_window_base(i.imm()),
        passed: ImmediateLayout::argument_count(i.imm()),
    };
    let leaf = SHAPE & !MEMO_FORWARD;
    match &held.read {
        MemoRead::Leaf(read) if SHAPE & MEMO_FORWARD == 0 => {
            read.run(leaf, vm, arguments, this, None)
        }
        MemoRead::Forward {
            base,
            field,
            method_field,
            params,
            method,
            read,
        } if SHAPE & MEMO_FORWARD != 0 => {
            let base =
                read_base_in_lane(quench_runtime::bytecode::FieldBase(*base), arguments, this)?;
            let receiver = vm.record_field_formed_hit(*field, base)?;
            let record = vm
                .heap_reads()
                .object_record_by_id(receiver.direct_object_index()?);
            if vm.record_field_formed_hit_in(*method_field, record)? != *method {
                return None;
            }
            // A memo's method binds no lexical `this` (`memoize_read_in_lane`), so the receiver, a
            // direct object, is its `this` (`receiver_this_in_lane`), and a step on `this` reads
            // its record.
            // The call passes the parameters in order, so its argument `k` is parameter `k`.
            read.run(leaf, vm, arguments.within(*params), receiver, Some(record))
        }
        _ => None,
    }
}

/// The object a read body's field record names: `this`, or the parameter its activation
/// would hold in that register; `None` for an unpassed one, whose `undefined` no read hits.
#[inline(always)]
pub(super) fn read_base_in_lane(
    base: quench_runtime::bytecode::FieldBase,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    match base.register_index() {
        Some(register) => arguments.get(register),
        // A local base (`FieldBase::local`) names no activation register; the call runs.
        None if base.local_index().is_some() => None,
        None => Some(this),
    }
}

/// The `returning_miss` kind of a value record that returns its result from the frame.
pub(super) fn returning_kind(instruction: WideInstruction) -> Option<u8> {
    if !instruction.returns_from_frame() {
        return None;
    }
    let traits = instruction.op().traits();
    if traits.has(Traits::RETURNING_FIELD) {
        Some(RETURNING_FIELD)
    } else if traits.has(Traits::RETURNING_UNARY) {
        Some(RETURNING_UNARY)
    } else if traits.has(Traits::RETURNING_BINARY) {
        Some(RETURNING_BINARY)
    } else if traits.has(Traits::RETURNING_OBJECT) {
        Some(RETURNING_OBJECT)
    } else if traits.has(Traits::RETURNING_OBJECT_LITERAL) {
        Some(RETURNING_OBJECT_LITERAL)
    } else if traits.has(Traits::RETURNING_LITERAL) {
        Some(RETURNING_LITERAL)
    } else {
        None
    }
}

/// The value of a `Unary` (`unary`) or `Binary` record whose operands the lane's own values
/// decline, made by the general operation in place (`unwound_in_place`): it may reach guest
/// code (an object's `ToPrimitive` hook) or throw, which is raised at the record. `Err` is the
/// record the run goes on at: the handler a throw entered, or the general path, also for an
/// operand the lane cannot read. Out of line, so the returning handlers keep their code.
#[cold]
#[inline(never)]
pub(super) fn operation_in_place(
    cx: *mut LaneContext,
    ip: Ip,
    r: Registers,
    i: &LaneInstruction,
    unary: bool,
) -> Result<Value, Ip> {
    let operator = i.imm();
    if unary {
        let operand = r.get(i.b);
        return unwound_in_place(cx, ip, |vm, code| vm.unary(code, operator, operand));
    }
    let (Some(left), Some(right)) = (
        operand_value_in_lane(cx, r, i.b),
        operand_value_in_lane(cx, r, i.c),
    ) else {
        return Err(exit(ip));
    };
    unwound_in_place(cx, ip, |vm, code| vm.binary(code, operator, left, right))
}

/// The protocol miss body of a returning constant-right `Binary` of operator `operator` (a
/// `BinaryOperator`'s value) at leaf form `LEAF` (`protocol_misses::returns`): `returning_operator_miss`
/// of an arithmetic operator, `returning_relation_miss` of a relational one; `None` for any other value.
pub(super) const fn returning_operator_miss_of<const LEAF: u8>(operator: u8) -> Option<Handler> {
    macro_rules! pick {
        ($op:expr) => {
            returning_operator_miss::<{ $op }, true, LEAF> as Handler
        };
    }
    macro_rules! relation {
        ($op:expr) => {
            returning_relation_miss::<{ $op }, LEAF> as Handler
        };
    }
    match arithmetic_operators!(operator as u32, pick) {
        Some(handler) => Some(handler),
        None => relation_operators!(operator as u32, relation),
    }
}

/// The kind a returning `GetField` takes on its first run (`row_returning_field_first`),
/// which its record and site alone decide.
pub(super) fn returning_field_first_kind<const LEAF: u8>(
    vm: &Vm,
    code: &ResidualProgram,
    i: &LaneInstruction,
) -> Handler {
    if i.b != quench_runtime::bytecode::FieldBase::NESTED && vm.is_private_name(i.imm()) {
        return field_return_row::<LEAF>(RETURNING_FIELD_PRIVATE);
    }
    if is_single_field_base(i.b) && !vm.reads_function_info(i.imm()) {
        by_leaf!(LEAF, |L| single_base_handler(
            i.b,
            generated_row!(FIELD_LEAF_READ, ACC_NONE, returning_site(true, L)),
            generated_row!(FIELD_LEAF_READ, ACC_NONE, returning_site(false, L)),
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD, L) as Handler
        ))
    } else if field_site_tier_in_lane(vm, code, i) == FieldSiteTier::Nested {
        field_return_row::<LEAF>(RETURNING_FIELD_NESTED)
    } else {
        field_return_row::<LEAF>(RETURNING_FIELD)
    }
}

/// The protocol row of a returning `GetField` of `kind` (a `RETURNING_FIELD*` kind) at leaf form
/// `LEAF`: its RETURN code (`returning_code`), which `returning_miss` completes.
pub(super) fn field_return_row<const LEAF: u8>(kind: u8) -> Handler {
    by_leaf!(LEAF, |L| match kind {
        RETURNING_FIELD =>
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD, L) as Handler,
        RETURNING_FIELD_OWN =>
            returning_row_of!(quench_runtime::bytecode::FIELD_READ, RETURNING_FIELD_OWN, L)
                as Handler,
        RETURNING_FIELD_POLYMORPHIC => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_POLYMORPHIC,
            L
        ) as Handler,
        RETURNING_FIELD_HOLDER => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_HOLDER,
            L
        ) as Handler,
        RETURNING_FIELD_INHERITED => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_INHERITED,
            L
        ) as Handler,
        RETURNING_FIELD_NESTED => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_NESTED,
            L
        ) as Handler,
        RETURNING_FIELD_PRIVATE => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_PRIVATE,
            L
        ) as Handler,
        RETURNING_FIELD_GETTER => returning_row_of!(
            quench_runtime::bytecode::FIELD_READ,
            RETURNING_FIELD_GETTER,
            L
        ) as Handler,
        _ => unreachable!("a returning GetField's kind is a field kind"),
    })
}
