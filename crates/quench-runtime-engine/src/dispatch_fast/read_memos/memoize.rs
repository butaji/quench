//! dispatch_fast: recording the read memo a call record's read answers with.
#![allow(unused_imports)]
use super::*;

/// The cache entry of the field `hit` names, as the memo's steps read it.
fn hit_entry(vm: &Vm, hit: FieldHit) -> quench_runtime::vm::FieldCache {
    match hit {
        FieldHit::Own(cache) | FieldHit::Holder(cache) => vm.field_cache_entry(cache),
    }
}

/// The memo of a forwarding read `target` answers a call with `arguments` on `this`: the leaf
/// read of the method it forwards to, with its steps as whole-word compares of the objects this
/// call read (`MemoLeaf::formed`); `None` where that read does not memoize.
fn forward_memo_read(
    vm: &mut Vm,
    code: &ResidualProgram,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<MemoRead> {
    // SAFETY: as for `ForwardRead::of`.
    let forward = unsafe { ForwardRead::of(vm, target) }?;
    let (method, _) = forward.method(vm, code, arguments, this)?;
    // SAFETY: as `Vm::script_call_entry`; copy before any leaf class refresh touches `script_targets`.
    let inner = unsafe { *vm.script_call_entry(method)? };
    if !inner.entry.reads() || inner.this_binding() == ThisBinding::Lexical {
        return None;
    }
    // SAFETY: as for `LeafRead::of`.
    let inner_read = unsafe { LeafRead::of(vm, &inner) }?;
    let leaf = MemoLeaf::of(vm, code, inner_read)?;
    let (field, method_field) = (hit_entry(vm, forward.field), hit_entry(vm, forward.method));
    let base = read_base_in_lane(
        quench_runtime::bytecode::FieldBase(forward.base),
        arguments,
        this,
    );
    let receiver = base.and_then(|base| vm.record_field_entry_hit(field, base));
    let read = method_leaf(vm, target, &inner, receiver, leaf, arguments);
    Some(MemoRead::Forward {
        base: forward.base,
        field: base.map_or(field, |base| vm.formed_entry(field, base)),
        method_field: receiver.map_or(method_field, |receiver| {
            vm.formed_entry(method_field, receiver)
        }),
        params: target.params,
        method,
        read,
    })
}

/// The leaf a forwarding memo runs for the method's receiver: formed on the call's parameters
/// when the method binds `this` to that receiver (`receiver_this_in_lane`), else as it is.
fn method_leaf(
    vm: &Vm,
    target: &ScriptCallTarget,
    inner: &ScriptCallTarget,
    receiver: Option<Value>,
    leaf: MemoLeaf,
    arguments: ReadArguments,
) -> MemoLeaf {
    match receiver.and_then(|receiver| receiver_this_in_lane(vm, inner.this_binding(), receiver)) {
        Some(method_this) => leaf.formed(vm, arguments.within(target.params), method_this),
        None => leaf,
    }
}

/// The memo read of `target` for a call with `arguments` on `this`: a forwarding target's
/// (`forward_memo_read`), else its own leaf read; `None` where the read does not memoize.
fn memo_read_of(
    vm: &mut Vm,
    code: &ResidualProgram,
    target: &ScriptCallTarget,
    arguments: ReadArguments,
    this: Value,
) -> Option<MemoRead> {
    if target.entry == CallEntry::ForwardsRead {
        return forward_memo_read(vm, code, target, arguments, this);
    }
    // SAFETY: as for `LeafRead::of`.
    let read = unsafe { LeafRead::of(vm, target) }?;
    MemoLeaf::of(vm, code, read).map(|read| MemoRead::Leaf(read.formed(vm, arguments, this)))
}

/// Holds `memo` for its call record `site` in the slot the site already holds
/// (`CallOperand::memo`), or in a new slot, which the table clears to make room for when full.
fn store_read_memo(memos: &mut Vec<ReadMemo>, site: Ip, memo: ReadMemo) {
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
}

/// Names `target`'s callee at the call record `site`, which a memo answers from now on: no call
/// of it links its record, and the bodies that inline it read the callee from the record
/// (`site_targets_in_lane`).
fn note_memo_callee(vm: &Vm, site: Ip, target: &ScriptCallTarget) {
    // SAFETY: `site` is a record of the running view.
    vm.note_site_callee(
        unsafe { &(*site).call_link },
        crate::compiled::CallTarget {
            callee: crate::compiled::CalleeBinding::Identity(target.callee),
            function: target.function,
        },
    );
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
    note_memo_callee(vm, site, target);
    if target.this_binding() == ThisBinding::Lexical {
        return;
    }
    let Some(read) = memo_read_of(vm, code, target, arguments, this) else {
        return;
    };
    let handler = script_call_memo_handler(read.shape());
    let memo = ReadMemo {
        site,
        callee: target.callee,
        admission: vm.lane_stack.current_admission(),
        this_binding: target.this_binding(),
        read,
    };
    store_read_memo(&mut vm.lane_stack.resolved.read_memos, site, memo);
    requicken(cx, site, handler);
}
