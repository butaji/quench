//! dispatch_fast: read memos.
#![allow(unused_imports)]
use quench_runtime::staged::Arenas;
use super::*;
use quench_runtime::staged::Concrete;

#[path = "read_memos/memoize.rs"]
mod memoize;
use memoize::memoize_read_in_lane;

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
        // SAFETY: `target` is a forwarding target of the running program.
        unsafe { forwarded_read_target(vm, code, target, arguments, this) }?
    } else {
        (*target, arguments, this)
    };
    match target.entry {
        // The receiver the call binds (`direct_call_this_in_lane`), which is what it returns.
        CallEntry::ReadsThis => Some(this),
        // SAFETY: a capture-read target of the running program.
        CallEntry::ReadsCapture => unsafe { read_capture_in_lane(vm, &target) },
        // SAFETY: as for `LeafRead::of`.
        _ => unsafe { LeafRead::of(&target) }?.run(vm, code, arguments, this),
    }
}

/// The leaf read a forwarding read (`CallEntry::ForwardsRead`) answers with: the method it
/// forwards to, with the receiver and arguments that method binds, and the call's arguments
/// as its parameters take them.
///
/// # Safety
/// As `ForwardRead::of`: `target` is a `CallEntry::ForwardsRead` target of the running program.
#[inline]
unsafe fn forwarded_read_target(
    vm: &mut Vm,
    code: &ResidualProgram,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<(ScriptCallTarget, ReadArguments, Value)> {
    // SAFETY: as for `ForwardRead::of`.
    let (callee, receiver) =
        unsafe { ForwardRead::of(target) }?.method(vm, code, arguments, this)?;
    // SAFETY: as `Vm::script_call_entry`.
    let inner = unsafe { *vm.script_call_entry(callee)? };
    if !inner.entry.reads() {
        return None;
    }
    let inner_this = direct_call_this_in_lane(vm, &inner, receiver)?;
    // The call passes the parameters in order, so its argument `k` is parameter `k`.
    Some((inner, arguments.within(target.params), inner_this))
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
            quench_runtime::tier_surface::EnvironmentRuns::read_storage(slots, slot)
        };
    }
    let (run, root) = vm.walked_capture_slots(target.env, false, depth)?;
    vm.owned_capture(run, root, slot)
}

/// The values a call that a read answers passed (`call_read_in_lane`): parameter `k` is the
/// call window's register `base + k` while `k < passed`, else unpassed. A concrete value,
/// not a closure, so the reads it feeds are one copy whatever forwarded them.
/// `call_read_in_lane` of the call at `site`, memoized when it answers (`memoize_read_in_lane`). Out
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
        memoize_read_in_lane(cx, site, target, arguments, this);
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

/// Every bound own-field read (`own_formed_handler`), of `this` and of a register. The handlers of one site come in
/// pairs, `this` first, then a register's.
pub(super) fn own_bound_handlers() -> [LaneRow; OWN_FORMS.len() + OWN_FORMS.len()] {
    if cfg!(not(feature = "lane")) {
        return [LaneRow::NONE; OWN_FORMS.len() + OWN_FORMS.len()];
    }
    macro_rules! row {
        ($site:expr) => {
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, $site, false)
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
    base: Register,
    arguments: ReadArguments,
    this: Value,
    this_record: Option<&quench_runtime::tier_surface::Object>,
) -> Option<Value> {
    match this_record {
        Some(record) if base.raw() == quench_runtime::bytecode::FieldBase::THIS.0 => {
            vm.record_field_formed_hit_in(field, record)
        }
        _ => vm.record_field_formed_hit(
            field,
            read_base_in_lane(super::memo_leaves::field_base(base), arguments, this)?,
        ),
    }
}

/// The `script_call_memo_miss` instantiation of memo shape `shape` (`MemoRead::shape`).
pub(super) fn script_call_memo_handler(shape: u8) -> LaneRow {
    const _: () = assert!(MEMO_NESTED < MEMO_FORWARD);
    macro_rules! shapes {
        ($($shape:expr),*) => {
            match shape {
                $(shape if shape == $shape => protocol_handler::<{ quench_runtime::bytecode::index::CALL }, ACC_NONE, { protocol_family::FRAME_CALL | ($shape as u16) }>(),)*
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

/// The memo the call record `site` made, in the slot it names (`CallOperand::memo`). Only a site whose row
/// is its memo row reads it: the table retires every site's row when it empties (`retire_read_memos`), so
/// the slot names this site's own memo whenever the row is a memo row.
#[inline(always)]
pub(super) fn site_read_memo<'a>(memos: &'a [ReadMemo], site: &LaneInstruction) -> Option<&'a ReadMemo> {
    // SAFETY: a memo's site is a call record (`Op::makes_script_call`), whose operand is `call`.
    let slot = unsafe { site.operand.call.memo };
    memos.get(slot as usize)
}

/// Requickens each site of `memos` back to its full call row (`Why::RETIRE`) and empties the table: the
/// event that makes every memo stale (`CallOperand::memo` slots name nothing after it).
pub(crate) fn retire_read_memos(memos: &mut Vec<ReadMemo>) {
    for memo in memos.drain(..) {
        // SAFETY: a memo's view is the first record of the view its site lies in, which is alive while the
        // table holds the memo: a collection retires the table before it frees any program's views.
        unsafe {
            requicken_at(
                memo.view,
                memo.site,
                call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>(),
                crate::dispatch_fast::rewrite::Why::RETIRE,
            )
        };
    }
}

/// The memo of the call record `i` as the in-place body its call runs (`call_native::InPlaceBody`,
/// `step_in_place_call_of`, which admits the callee against the memo's): the value the memo answers
/// the call with (`ReadMemo`), or `None` where the memo is stale, the call a construction's
/// (`constructing_in_lane`), or a hit misses.
pub(super) struct MemoLane<'a, const SHAPE: u8> {
    vm: &'a Vm,
    pub(super) held: &'a ReadMemo,
    r: Registers,
    i: &'a LaneInstruction,
}

impl<'a, const SHAPE: u8> MemoLane<'a, SHAPE> {
    /// The body of the memo the call record `i` made; `None` where the slot holds another site's.
    ///
    /// # Safety
    /// `cx` is the running lane's context and `i` its call record.
    pub(super) unsafe fn at(
        cx: *mut LaneContext,
        r: Registers,
        i: &'a LaneInstruction,
    ) -> Option<Self> {
        let vm: &Vm = unsafe { vm(cx) };
        let held = site_read_memo(&vm.lane_stack.resolved.read_memos, i)?;
        Some(Self { vm, held, r, i })
    }
}

impl<const SHAPE: u8> quench_runtime::staged::call_native::InPlaceBody<Concrete<Arenas>>
    for MemoLane<'_, SHAPE>
{
    #[inline(always)]
    fn in_place_value(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        receiver: u64,
        _arguments: u64,
        _miss: (),
    ) -> Option<u64> {
        let (vm, held, i) = (self.vm, self.held, self.i);
        // A memo's steps read `this` only as a field base, which hits on a direct object alone: the
        // receiver binds itself then (`receiver_this_in_lane`), and any other receiver, whatever it
        // binds, misses the step as its binding would, so the receiver stands for `this` untested.
        let arguments = ReadArguments {
            registers: self.r,
            base: ImmediateLayout::call_window_base(i.imm()),
            passed: ImmediateLayout::argument_count(i.imm()),
        };
        run_memo_steps::<SHAPE>(vm, held, arguments, Value::from_bits(receiver)).map(Value::to_bits)
    }
}

/// The steps of memo `held` that shape `SHAPE` names, run on the call's `arguments` and `this`:
/// a leaf step, or a forwarded one whose method the memo holds (`MemoRead::Forward`).
#[inline(always)]
fn run_memo_steps<const SHAPE: u8>(
    vm: &Vm,
    held: &ReadMemo,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    let leaf = SHAPE & !MEMO_FORWARD;
    match &held.read {
        MemoRead::Leaf(read) if SHAPE & MEMO_FORWARD == 0 => {
            read.run(leaf, vm, arguments, this, None)
        }
        MemoRead::Forward { .. } if SHAPE & MEMO_FORWARD != 0 => {
            run_forwarded_memo_steps::<SHAPE>(vm, held, arguments, this)
        }
        _ => None,
    }
}

/// The forwarded arm of `run_memo_steps`: the memo's method must still be the receiver's own
/// method field, and its steps run on the receiver. Out of line, so the leaf hit stays inline.
#[cold]
#[inline(never)]
fn run_forwarded_memo_steps<const SHAPE: u8>(
    vm: &Vm,
    held: &ReadMemo,
    arguments: ReadArguments,
    this: Value,
) -> Option<Value> {
    let leaf = SHAPE & !MEMO_FORWARD;
    let MemoRead::Forward {
        base,
        field,
        method_field,
        params,
        method,
        read,
    } = &held.read
    else {
        return None;
    };
    let base = read_base_in_lane(quench_runtime::bytecode::FieldBase(base.raw()), arguments, this)?;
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
        let operand = r.get(Register::from_raw(i.b));
        return unwound_in_place(cx, ip, |vm, code| vm.unary(code, operator, operand));
    }
    let (Some(left), Some(right)) = (
        operand_value_in_lane(cx, r, i.b),
        operand_value_in_lane(cx, r, i.c),
    ) else {
        return Err(exit(cx, LaneExit::At((ip) as usize)));
    };
    unwound_in_place(cx, ip, |vm, code| vm.binary(code, operator, left, right))
}

/// The protocol miss body of a returning constant-right `Binary` of operator `operator` (a
/// `BinaryOperator`'s value) at leaf form `LEAF` (`protocol_misses::returns`): `returning_operator_miss`
/// of an arithmetic operator, `returning_relation_miss` of a relational one; `None` for any other value.
pub(super) const fn returning_operator_miss_of<const LEAF: u8>(operator: u8) -> Option<LaneRow> {
    by_leaf!(operator_leaf_key(LEAF), |KEY| returning_operator_miss_of_key::<KEY>(operator))
}

/// `returning_operator_miss_of` at the canonical leaf form `LEAF` (`operator_leaf_key`).
const fn returning_operator_miss_of_key<const LEAF: u8>(operator: u8) -> Option<LaneRow> {
    macro_rules! pick {
        ($op:expr) => {
            lane_row!(returning_operator_miss::<{ $op as u8 }, LEAF>; $op, LEAF)
        };
    }
    macro_rules! relation {
        ($op:expr) => {
            lane_row!(returning_relation_miss::<{ $op }, LEAF>; $op, LEAF)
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
) -> LaneRow {
    if i.b != quench_runtime::bytecode::FieldBase::NESTED && vm.is_private_name(Atom::from_raw(i.imm())) {
        return field_return_row::<LEAF>(RETURNING_FIELD_PRIVATE);
    }
    if is_single_field_base(FieldBase(i.b)) && !vm.reads_function_info(Atom::from_raw(i.imm())) {
        by_leaf!(LEAF, |L| single_base_handler(
            FieldBase(i.b),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(true, L), false),
            lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(false, L), false),
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD, L) as u16))
        ))
    } else if field_site_tier_in_lane(vm, code, i) == FieldSiteTier::Nested {
        field_return_row::<LEAF>(RETURNING_FIELD_NESTED)
    } else {
        field_return_row::<LEAF>(RETURNING_FIELD)
    }
}

/// The protocol row of a returning `GetField` of `kind` (a `RETURNING_FIELD*` kind) at leaf form
/// `LEAF`: its RETURN code (`returning_code`), which `returning_miss` completes.
pub(super) fn field_return_row<const LEAF: u8>(kind: u8) -> LaneRow {
    by_leaf!(LEAF, |L| match kind {
        RETURNING_FIELD =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD, L) as u16)),
        RETURNING_FIELD_OWN =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_OWN, L) as u16)),
        RETURNING_FIELD_POLYMORPHIC =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_POLYMORPHIC, L) as u16)),
        RETURNING_FIELD_HOLDER =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_HOLDER, L) as u16)),
        RETURNING_FIELD_INHERITED =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_INHERITED, L) as u16)),
        _ => field_return_special::<L>(kind),
    })
}

/// The protocol row of a returning `GetField` of a nested, private or getter `kind` at leaf form
/// `LEAF` (`field_return_row`).
fn field_return_special<const LEAF: u8>(kind: u8) -> LaneRow {
    by_leaf!(LEAF, |L| match kind {
        RETURNING_FIELD_NESTED =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_NESTED, L) as u16)),
        RETURNING_FIELD_PRIVATE =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_PRIVATE, L) as u16)),
        RETURNING_FIELD_GETTER =>
            lane_row!(returning_row; quench_runtime::bytecode::FIELD_READ as u16, L, protocol_family::RETURN | (returning_code(RETURNING_FIELD_GETTER, L) as u16)),
        _ => unreachable!("a returning GetField's kind is a field kind"),
    })
}
