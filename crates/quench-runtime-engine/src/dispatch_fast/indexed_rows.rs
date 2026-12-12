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

/// `base[key]` at site `ip` past the element row's dense arm, where no lookup runs guest code: a
/// symbol-keyed read this site made of the same shape and key reads its own slot; else a dense or
/// absent array element, a keyed read this site recorded, a typed array's element (`typed`) or a
/// string's element.
#[inline(always)]
fn index_read(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    raw_key: Value,
    typed: TypedRead,
) -> Option<Value> {
    if raw_key.is_heap()
        && let Some(value) = named_key_element(vm, base, raw_key)
    {
        return Some(value);
    }
    vm.site_keyed_own_read(ip.addr(), base, raw_key)
        .or_else(|| {
            typed_keys(cx)
                .then(|| vm.typed_read_without_meta(base, raw_key))
                .flatten()
        })
        .or_else(|| canonical_element_read(cx, vm, ip, base, raw_key, typed))
}

fn canonical_element_read(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    raw_key: Value,
    typed: TypedRead,
) -> Option<Value> {
    let key = vm.canonical_index_key(raw_key);
    let hit = if quench_runtime::staged::value::is_direct_array(
        &mut quench_runtime::staged::Concrete::new(std::ptr::null()),
        base.to_bits(),
    ) {
        direct_array_element(vm, ip, base, key)
    } else {
        ordinary_element(cx, vm, ip, base, key, typed)
    };
    hit.or_else(|| {
        typed_keys(cx)
            .then(|| vm.try_typed_index_get_in_lane(base, raw_key))
            .flatten()
    })
}

/// The element of a direct array past its dense arm: a named key's property, else an absent or site-recorded
/// element, or the array's length under its length key.
#[inline(always)]
fn direct_array_element(vm: &mut Vm, ip: Ip, base: Value, key: Value) -> Option<Value> {
    vm.dense_array_element(base, key)
        .or_else(|| {
            key.as_int()
                .is_none()
                .then(|| named_key_element(vm, base, key))
                .flatten()
        })
        .or_else(|| vm.absent_array_element(base, key))
        .or_else(|| site_keyed_get_in_lane(vm, ip, base, key))
        .or_else(|| vm.keyed_array_length(base, key))
}

/// The element of any other value than a direct array. A typed array answers every index read itself, never
/// its prototype chain (a BigInt kind's element too, which allocates), and a string every index inside its
/// length, so their reads come before the ordinary array probes, which would only decline them.
#[inline(always)]
fn ordinary_element(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    key: Value,
    typed: TypedRead,
) -> Option<Value> {
    vm.dense_array_element(base, key)
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::bigint_typed_element))
        .or_else(|| typed(cx, ip, vm, base, key))
        .or_else(|| allocated_element_in_lane(vm, base, key, Vm::string_element))
        .or_else(|| vm.absent_array_element(base, key))
        .or_else(|| site_keyed_get_in_lane(vm, ip, base, key))
        .or_else(|| vm.keyed_array_length(base, key))
}

/// A typed array's element read at a site (`index_read`).
type TypedRead = fn(*mut LaneContext, Ip, &mut Vm, Value, Value) -> Option<Value>;

/// A typed array's element at a site whose record has an operand that is no register: its typed row
/// reads registers only, so the site keeps its record.
fn operand_typed_element(
    _: *mut LaneContext,
    _: Ip,
    vm: &mut Vm,
    base: Value,
    key: Value,
) -> Option<Value> {
    vm.plain_typed_element(base, key)
}

/// Reads `base[key]` via `index_read`, choosing `row_typed_element` only when both operands are registers.
pub(super) fn read_indexed_element(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    i: &LaneInstruction,
    base: Value,
    key: Value,
) -> Option<Value> {
    let registers = [i.b, i.c]
        .iter()
        .all(|&field| field <= quench_runtime::bytecode::REGISTER_MASK);
    let typed: TypedRead = if registers {
        row_typed_element
    } else {
        operand_typed_element
    };
    index_read(cx, vm, ip, base, key, typed)
}

script_handler! {
    /// `GetIndex` past the element row's dense arm (`protocol_misses::element::GET_INDEX`): the site's
    /// host read (`read_indexed_element`), which runs no guest code. A read it refuses (a getter, a proxy, a key to
    /// convert, a nullish base) takes the general step; the row keeps no host call so its dense read
    /// makes none.
    pub(crate) fn get_index_miss<>(cx, r, ip, i, view) {
        let (Some(base), Some(key)) = (operand_value_in_lane(cx, r, i.b), operand_value_in_lane(cx, r, i.c)) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        let Some(value) = read_indexed_element(cx, unsafe { vm(cx) }, ip, i, base, key) else {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        };
        r.set(i.a, value);
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// A typed array's element at an index key (`Vm::plain_typed_element`), which no dense array
/// read before it serves: the site then reads it through its typed element row
/// (`TYPED_KIND_SITES`), whose site fixes the kind (`requicken_typed`).
pub(super) fn row_typed_element(
    cx: *mut LaneContext,
    ip: Ip,
    vm: &mut Vm,
    base: Value,
    key: Value,
) -> Option<Value> {
    let value = vm.plain_typed_element(base, key)?;
    vm.publish_typed_view(base);
    requicken_typed(cx, ip, true, vm.typed_array_kind_of(base));
    Some(value)
}

/// Switches the element record at `ip` to its typed row, read or store, for the element kind
/// `kind` names: the record's immediate holds the native kind's index, which the row's view
/// proof reads (`LaneFrame::kept_view`). A kind with no native element keeps the record.
pub(super) fn requicken_typed(
    cx: *mut LaneContext,
    ip: Ip,
    read: bool,
    kind: Option<TypedArrayKind>,
) {
    let Some(index) = kind.and_then(quench_runtime::staged::typed_elements::native_kind_index)
    else {
        return;
    };
    // SAFETY: `ip` is a live element record of the view; an element record's operand holds no
    // loop site or call target, so its immediate is free for the kind.
    unsafe { (*ip.cast_mut()).operand.imm = index };
    let handler = element_typed_row(read, index);
    requicken(cx, ip, handler);
}

/// The element row's host store (`set_index_miss`) of `value` at `object[key]` for
/// the record at `ip`: a hole, a symbol, a dense replacement or append, a typed array's number,
/// a plain string key or an index property; `false` stores nothing, which the general step takes.
fn index_write(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    if key.is_heap() && vm.try_plain_string_key_set(object, key, value) {
        note_allocation(vm);
        return true;
    }
    let wrote = symbol_or_element_store(cx, vm, ip, object, key, value)
        || index_or_key_store(vm, object, key, value)
        || (typed_keys(cx)
            && (vm.try_typed_index_set_in_lane(object, key, value)
                || vm.typed_store_without_meta(object, key, value)));
    if !wrote {
        return false;
    }
    // Appending an element or adding a property can allocate.
    note_allocation(vm);
    true
}

script_handler! {
    /// `SetIndex` past the element row's dense arm (`protocol_misses::element::SET_INDEX`): the site's
    /// host store (`index_write`), which runs no guest code. A store it refuses takes the general step;
    /// the row keeps no host call so its dense store makes none.
    pub(crate) fn set_index_miss<>(cx, r, ip, i, view) {
        if !index_write(cx, unsafe { vm(cx) }, ip, r.get(i.b), r.get(i.c), r.get(i.a)) {
            resume!(cx, general_step(cx, r, ip, Carried::script_in(cx, view)))
        }
        // Reactively demote proved-array write sites that append so iterations stop re-proving storage.
        if i.handler() == lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, FLAG_SET).dispatch() as *const () {
            requicken(cx, ip, element_protocol_row(false));
        }
        next!(cx, r, following(ip), Carried::script_in(cx, view))
    }
}

/// Whether the running program keys its tables by value (`KeyRule::TypedValue`, as Lua does).
fn typed_keys(cx: *mut LaneContext) -> bool {
    // SAFETY: the context's program outlives the lane run.
    unsafe { (*(*cx).code).key_rule == quench_runtime::bytecode::KeyRule::TypedValue }
}

/// The stores of `index_write` that the record's hole, symbol, dense and typed paths serve, in
/// the order they are tried.
fn symbol_or_element_store(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    if key.as_int().is_some() {
        return int_element_store(cx, vm, ip, object, key, value);
    }
    vm.try_fill_record_hole(object, key, value)
        || vm.site_symbol_set(ip.addr(), object, key, value)
        || vm.try_replace_dense_element(object, key, value)
        || vm.try_append_dense_element(object, key, value)
        || vm.try_fill_dense_hole(object, key, value)
        || vm.try_site_symbol_set(ip.addr(), object, key, value)
        || vm.try_host_private_symbol_set(object, key, value)
        || row_typed_store(cx, ip, vm, object, key, value)
}

fn int_element_store(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    vm.try_append_dense_element(object, key, value)
        || vm.try_fill_record_hole(object, key, value)
        || vm.try_replace_dense_element(object, key, value)
        || vm.try_fill_dense_hole(object, key, value)
        || row_typed_store(cx, ip, vm, object, key, value)
}

/// The stores of `index_write` that remain after `symbol_or_element_store`: a typed array's
/// bigint and a plain string key. An index key is an element of the object's indexed store, which
/// only the element paths above and the general step write.
fn index_or_key_store(vm: &mut Vm, object: Value, key: Value, value: Value) -> bool {
    vm.array_index_key(key)
        .is_some_and(|index| vm.typed_array_set_bigint(object, index as usize, value))
        || vm.try_plain_string_key_set(object, key, value)
}

/// A store of a number at an index of a typed array, which none of the array and symbol
/// paths before it serve: the site then stores through its typed element row (`TYPED_KIND_SITES`).
pub(super) fn row_typed_store(
    cx: *mut LaneContext,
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
        requicken_typed(cx, ip, false, vm.typed_array_kind_of(object));
    }
    stored
}
