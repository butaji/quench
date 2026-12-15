//! dispatch_fast: recording the read memo a call record's read answers with.
use super::*;
use quench_runtime::vm::Rests;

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
    let forward = unsafe { ForwardRead::of(target) }?;
    let (method, _) = forward.method(vm, code, arguments, this)?;
    // SAFETY: as `Vm::script_call_entry`.
    let inner = unsafe { *vm.script_call_entry(method)? };
    if !inner.entry.reads() || inner.this_binding == ThisBinding::Lexical {
        return None;
    }
    // SAFETY: as for `LeafRead::of`.
    let inner_read = unsafe { LeafRead::of(&inner) }?;
    let leaf = MemoLeaf::of(vm, code, inner_read)?;
    let (field, method_field) = (hit_entry(vm, forward.field), hit_entry(vm, forward.method));
    let base = read_base_in_lane(forward.base, arguments, this);
    let receiver = base.and_then(|base| vm.record_field_entry_hit(field, base));
    let read = method_leaf(vm, target, &inner, receiver, leaf, arguments);
    Some(MemoRead::Forward {
        base: crate::dispatch_fast::memo_leaves::memo_base(forward.base),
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
    match receiver.and_then(|receiver| receiver_this_in_lane(vm, inner.this_binding, receiver)) {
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
    let read = unsafe { LeafRead::of(target) }?;
    MemoLeaf::of(vm, code, read).map(|read| MemoRead::Leaf(read.formed(vm, arguments, this)))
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

/// The lane view of the running function, which holds the call record `site` and whose `retiring_hint` retirement
/// reaches (`quicken_ordinary_native`); `None` where the running function has none, or its view is not the running base.
fn site_view_in_lane<'a>(cx: *mut LaneContext) -> Option<&'a quench_runtime::vm::engine_types::LaneView> {
    // SAFETY: the running lane's context keeps the program's views live for the run.
    let views = unsafe { &*(*cx).views };
    let function = crate::dispatch_fast::running_function_in_lane(cx);
    // An inlined region's site lies in a view whose records are not the running base: no hint reaches it, so no memo.
    views
        .get(function as usize)
        .and_then(crate::dispatch_fast::program_store::derived_lane_view)
        .filter(|view| view.records() == unsafe { (*cx).base })
}

/// Pushes the holder fact `entry` rests on, read off `object`, when it names a prototype holder (`holder_rests`); `None`
/// where a fact cannot be held.
fn push_entry_rests(vm: &mut Vm, entry: quench_runtime::vm::FieldCache, object: Value, rests: &mut Vec<Rests>) -> Option<()> {
    if entry.holder == quench_runtime::vm::NO_FIELD_HOLDER {
        return Some(());
    }
    rests.push(vm.holder_rests(object)?);
    Some(())
}

/// The holder facts the leaf `leaf` bakes for a call with `arguments` on `this`: its field's, and a nested read's second.
fn leaf_rests(vm: &mut Vm, leaf: &MemoLeaf, arguments: ReadArguments, this: Value, rests: &mut Vec<Rests>) -> Option<()> {
    let (base, field, second) = match *leaf {
        MemoLeaf::Field { base, field }
        | MemoLeaf::Element { base, field, .. }
        | MemoLeaf::Length { base, field } => (base, field, None),
        MemoLeaf::Nested { base, field, second } => (base, field, Some(second)),
    };
    let object = read_base_in_lane(crate::dispatch_fast::memo_leaves::field_base(base), arguments, this)?;
    push_entry_rests(vm, field, object, rests)?;
    let Some(second) = second else {
        return Some(());
    };
    let inner = vm.record_field_entry_hit(field, object)?;
    push_entry_rests(vm, second, inner, rests)
}

/// The holder facts `read` bakes into its steps for a call with `arguments` on `this`, each read off the object its
/// step reads: a forwarding read's receiver's method, and its leaf on the receiver. `None` where a fact cannot be held.
fn baked_rests(vm: &mut Vm, read: &MemoRead, arguments: ReadArguments, this: Value) -> Option<Vec<Rests>> {
    let mut rests = Vec::new();
    match read {
        MemoRead::Leaf(leaf) => leaf_rests(vm, leaf, arguments, this, &mut rests)?,
        MemoRead::Forward { base, field, method_field, params, read, .. } => {
            let object = read_base_in_lane(crate::dispatch_fast::memo_leaves::field_base(*base), arguments, this)?;
            push_entry_rests(vm, *field, object, &mut rests)?;
            let receiver = vm.record_field_entry_hit(*field, object)?;
            push_entry_rests(vm, *method_field, receiver, &mut rests)?;
            leaf_rests(vm, read, arguments.within(*params), receiver, &mut rests)?;
        }
    }
    Some(rests)
}

/// Holds the record at `pc` of `view` on the holder facts `read` bakes (`baked_rests`): a write that retires one of them
/// returns the record to its full call row, which takes no memo. `false` where a fact cannot be held.
fn hold_baked_rests(vm: &mut Vm, read: &MemoRead, arguments: ReadArguments, this: Value, view: &quench_runtime::vm::engine_types::LaneView, pc: u32) -> bool {
    let Some(rests) = baked_rests(vm, read, arguments, this) else {
        return false;
    };
    let row = call_row::<{ protocol_family::SCRIPT_CALL | protocol_misses::script_call::FULL as u16 }>();
    let hint: std::rc::Rc<dyn quench_runtime::code_dependencies::DependentCode> = view.retiring_hint(pc, row);
    rests.into_iter().all(|rest| vm.hold_rests(rest, &hint))
}

/// Whether a memo of a call to `target` may be held: a lexical `this`, or a condition that refuses
/// cached calls, would outlive the memo, so it is not held.
fn memo_admissible(vm: &Vm, target: &ScriptCallTarget) -> bool {
    target.this_binding != ThisBinding::Lexical && !vm.lane_stack.refuses_any()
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
    if !memo_admissible(vm, target) {
        return;
    }
    let Some(view) = site_view_in_lane(cx) else { return; };
    // SAFETY: `site` is a record of the running view.
    let pc = unsafe { crate::dispatch_fast::this_trust::record_pc(cx, site) } as u32;
    let Some(read) = memo_read_of(vm, code, target, arguments, this) else { return; };
    if !hold_baked_rests(vm, &read, arguments, this, view, pc) {
        return;
    }
    hold_read_memo(cx, vm, site, target, view, read);
}

/// Holds `read` as the memo of `site` for the call `target` made in `view`, and installs the site's
/// handler for the memo's form.
fn hold_read_memo(
    cx: *mut LaneContext,
    vm: &mut Vm,
    site: Ip,
    target: &ScriptCallTarget,
    view: &quench_runtime::vm::engine_types::LaneView,
    read: MemoRead,
) {
    let handler = script_call_memo_handler(read.shape());
    let memo = ReadMemo {
        site,
        // The first record of the view the running function's records lie in, which `view` is (`site_view_in_lane`).
        view: view.records(),
        callee: target.callee,
        this_binding: target.this_binding,
        read,
    };
    crate::dispatch_fast::proof::sites::store_memo(&mut vm.lane_stack.resolved.read_memos, site, memo);
    requicken(cx, site, handler, crate::dispatch_fast::rewrite::Why::INSTALL);
}
