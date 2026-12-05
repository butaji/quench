//! dispatch_fast: indexed rows.
#![allow(unused_imports)]
use super::*;

/// `plain_keyed_get` at lane site `ip`, recording the own slot a symbol or index key's proof
/// gives for the site's next read (`Vm::site_keyed_own_read`). Out of line: the site's hits
/// skip it.
#[inline(never)]
pub(super) fn site_keyed_get_in_lane(
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    key: Value,
) -> Option<Value> {
    let value = vm.plain_keyed_get(base, key)?;
    vm.record_site_keyed_read(ip.addr(), base, key);
    Some(value)
}

/// An element whose lane `read` allocates: a one-unit string (`Vm::string_element`) or a BigInt (`Vm::bigint_typed_element`).
#[inline(never)]
pub(super) fn allocated_element_in_lane(
    vm: &mut Vm,
    base: Value,
    key: Value,
    read: fn(&mut Vm, Value, Value) -> Option<Value>,
) -> Option<Value> {
    let value = read(vm, base, key)?;
    note_allocation(vm);
    Some(value)
}

/// A `GetIndex` of `base[key]` past the lane's reads within a frameless activation: the
/// general read made in place (`in_place_in_lane`), as `row_get_field_beside_activations`
/// makes a field's, so a getter, proxy or throw makes the activations frames only when it
/// runs.
#[cold]
#[inline(never)]
pub(super) fn get_index_beside_activations_in_lane(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    base: Value,
    key: Value,
) -> Resumed {
    let value = match unwound_in_place(cx, ip, |vm, code| vm.get_index(code, base, key)) {
        Ok(value) => value,
        Err(next) => return Resumed::Exit(next),
    };
    // Guest code the read ran made the activations frames, whose registers these are.
    let r = unsafe { (*cx).registers };
    r.set(i.a, value);
    Resumed::At(r, following(ip), Carried::script(cx))
}

/// The element row's host read (`ElementFrame`'s `index_get_host`) at site `ip` of `base[key]`
/// past the row's dense arm: a symbol-keyed read this site made of the same shape and key reads
/// its own slot; else a dense or absent array element, a keyed read this site recorded, a typed
/// array's or a string's element. Out of line, as `row_index_write`.
#[inline(never)]
pub(super) fn row_index_read(context: *mut (), ip: Ip, base: Value, key: Value) -> Option<Value> {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    if let Some(value) = vm.site_keyed_own_read(ip.addr(), base, key) {
        return Some(value);
    }
    let key = vm.canonical_index_key(key);
    // A typed array answers every index read itself, never its prototype chain (a BigInt kind's
    // element too, which allocates), and a string every index inside its length, so their reads
    // come before the ordinary array probes, which would only decline them.
    vm.dense_array_element(base, key)
        .or_else(|| named_key_element(vm, base, key))
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::bigint_typed_element))
        .or_else(|| row_typed_element(ip, vm, base, key))
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::string_element))
        .or_else(|| vm.absent_array_element(base, key))
        .or_else(|| site_keyed_get_in_lane(vm, ip, base, key))
        .or_else(|| vm.keyed_array_length(base, key))
}

/// A typed array's element at an index key (`Vm::plain_typed_element`), which no dense array
/// read before it serves: the site then reads it through its typed element row
/// (`TYPED_KIND_SITES`), whose site fixes the kind (`requicken_typed`).
pub(super) fn row_typed_element(ip: Ip, vm: &mut Vm, base: Value, key: Value) -> Option<Value> {
    let value = vm.plain_typed_element(base, key)?;
    vm.publish_typed_view(base);
    requicken_typed(ip, true, vm.typed_array_kind_of(base));
    Some(value)
}

/// Switches the element record at `ip` to its typed row, read or store, for the element kind
/// `kind` names: the record's immediate holds the native kind's index, which the row's view
/// proof reads (`LaneFrame::kept_view`). A kind with no native element keeps the record.
pub(super) fn requicken_typed(ip: Ip, read: bool, kind: Option<TypedArrayKind>) {
    let Some(index) = kind.and_then(quench_runtime::staged::typed_elements::native_kind_index)
    else {
        return;
    };
    // SAFETY: `ip` is a live element record of the view; an element record's operand holds no
    // loop site or call target, so its immediate is free for the kind.
    unsafe { (*ip.cast_mut()).operand.imm = index };
    let handler = element_typed_row(read, index);
    requicken(ip, handler);
}

/// A lane `GetIndex` of a symbol key whose proof records an inherited getter
/// (`Vm::proved_symbol_getter`): the getter runs as a frameless activation of the read's
/// record, as `getter_activation_in_lane` runs a field's, with the base as receiver. `Err`
/// carries the record to continue at: the general path for any other read.
#[inline(never)]
pub(super) fn index_getter_activation_in_lane(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    base: Value,
    key: Value,
) -> Result<(Registers, Ip), Ip> {
    // The getter's activation asks the admission word (`lane_activate_getter`).
    let vm = unsafe { vm(cx) };
    let Some(getter) = vm.proved_symbol_getter(base, key) else {
        return Err(exit(ip));
    };
    activate_getter_in_lane(cx, r, ip, getter, base, None)
}

/// `row_set_index_refused` past the lane's stores within a frameless activation: the general
/// store made in place (`in_place_in_lane`), strict as its record or function is.
#[cold]
#[inline(never)]
pub(super) fn row_set_index_activation(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> Resumed {
    let vm = unsafe { vm(cx) };
    let Some(function) = vm
        .lane_stack
        .top_frame()
        .map(|activation| activation.function())
    else {
        return Resumed::Exit(exit(ip));
    };
    // SAFETY: the context's program outlives the lane run, and `ip` is a record of the
    // innermost activation's view.
    let (code, pc) = unsafe { (&*(*cx).code, record_pc(cx, ip) as usize) };
    let body = code.function(function as usize);
    let instruction = body.widened(body.code[pc]);
    if !quench_runtime::staged::writes_element(instruction.op()) {
        return Resumed::Exit(exit(ip));
    }
    let strict = body.strict || instruction.boolean_flag().unwrap_or(false);
    let (object, key, value) = (r.get(i.b), r.get(i.c), r.get(i.a));
    if let Err(next) = unwound_in_place(cx, ip, |vm, code| {
        vm.set_index_mode(code, object, key, value, strict)
    }) {
        return Resumed::Exit(next);
    }
    // Guest code the store ran made the activations frames, whose registers these are.
    let r = unsafe { (*cx).registers };
    Resumed::At(r, following(ip), Carried::script(cx))
}

/// The element row's host store (`ElementFrame::index_set_host`) of `value` at `object[key]` for
/// the record at `ip`: a hole, a symbol, a dense replacement or append, a typed array's number,
/// a plain string key or an index property; `false` stores nothing, which the row's miss takes.
/// Out of line, as every store a lane handler makes through calls whose stack temporaries
/// escape: the handler's frame then holds none.
#[inline(never)]
pub(super) fn row_index_write(
    context: *mut (),
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    let vm = unsafe { vm(context.cast::<LaneContext>()) };
    if !symbol_or_element_store(vm, ip, object, key, value)
        && !index_or_key_store(vm, object, key, value)
    {
        return false;
    }
    // Appending an element or adding a property can allocate.
    note_allocation(vm);
    true
}

/// The stores of `row_index_write` that the record's hole, symbol, dense and typed paths serve, in
/// the order they are tried.
fn symbol_or_element_store(
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    vm.try_fill_record_hole(object, key, value)
        || vm.site_symbol_set(ip.addr(), object, key, value)
        || vm.try_replace_dense_element(object, key, value)
        || vm.try_append_dense_element(object, key, value)
        || vm.try_fill_dense_hole(object, key, value)
        || vm.try_site_symbol_set(ip.addr(), object, key, value)
        || vm.try_host_private_symbol_set(object, key, value)
        || row_typed_store(ip, vm, object, key, value)
}

/// The stores of `row_index_write` that remain after `symbol_or_element_store`: a typed array's
/// bigint, a plain string key, and an index property.
fn index_or_key_store(vm: &mut Vm, object: Value, key: Value, value: Value) -> bool {
    vm.array_index_key(key)
        .is_some_and(|index| vm.typed_array_set_bigint(object, index as usize, value))
        || vm.try_plain_string_key_set(object, key, value)
        || key
            .as_int()
            .and_then(|index| usize::try_from(index).ok())
            .is_some_and(|index| vm.set_plain_index_property(object, index, value).is_some())
}

/// A store of a number at an index of a typed array, which none of the array and symbol
/// paths before it serve: the site then stores through its typed element row (`TYPED_KIND_SITES`).
pub(super) fn row_typed_store(
    ip: Ip,
    vm: &mut Vm,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    let stored = vm
        .array_index_key(key)
        .is_some_and(|index| vm.typed_array_set_number(object, index as usize, value));
    if stored {
        // The typed row proves the view the VM publishes (`LaneFrame::kept_view`): unpublished, every
        // store would miss back here.
        vm.publish_typed_view(object);
        requicken_typed(ip, false, vm.typed_array_kind_of(object));
    }
    stored
}
