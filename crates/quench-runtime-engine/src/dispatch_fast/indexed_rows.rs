//! dispatch_fast: indexed rows.
use super::*;
use super::quickening::field_site_at;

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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn index_read<const TYPED: bool>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    key: Value,
    typed: TypedRead,
) -> Option<Value> {
    // A metatable miss must keep the original key for its hook.
    if TYPED {
        return vm.typed_read_without_meta(base, key);
    }
    if let Some(value) = vm.site_keyed_own_read(ip.addr(), base, key) {
        return Some(value);
    }
    let key = vm.canonical_index_key(key);
    if quench_runtime::staged::value::is_kind(
        &mut read_stage(cx),
        base.to_bits(),
        quench_runtime::value::Kind::DirectArray,
    ) {
        direct_array_element(vm, ip, base, key)
    } else {
        ordinary_element(cx, vm, ip, base, key, typed)
    }
}

/// The element of a direct array past its dense arm: a named key's property, else an absent or site-recorded
/// element, or the array's length under its length key.
#[cfg_attr(not(quench_unoptimized), inline(always))]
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn ordinary_element(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    base: Value,
    key: Value,
    typed: TypedRead,
) -> Option<Value> {
    vm.dense_array_element(base, key)
        .or_else(|| named_key_element(vm, base, key))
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
pub(super) fn read_indexed_element<const TYPED: bool>(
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
    index_read::<TYPED>(cx, vm, ip, base, key, typed)
}

miss_projection! {
    /// `GetIndex` past the element row's dense arm (`protocol_misses::element::GET_INDEX`): the site's
    /// host read (`read_indexed_element`), which runs no guest code. A read it refuses (a getter, a proxy, a key to
    /// convert, a nullish base) takes the general step; the row keeps no host call so its dense read
    /// makes none.
    pub(crate) fn get_index_miss<TYPED: bool>(cx, r, ip, i, view)
        let base = operand_value_in_lane(cx, r, i.b);
        let key = operand_value_in_lane(cx, r, i.c);
        => let Some(value) = base.zip(key).and_then(|(base, key)| read_indexed_element::<TYPED>(cx, unsafe { vm(cx) }, ip, i, base, key))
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
    requicken_typed(cx, ip, true, vm.typed_array_kind(base));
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
    let Some((index, proof)) = crate::dispatch_fast::proof::sites::prove_typed_kind(kind) else {
        return;
    };
    // SAFETY: `ip` is a live element record of the view; an element record's operand holds no
    // loop site or call target, so its immediate is free for the kind.
    unsafe { (*ip.cast_mut()).operand.imm = index };
    let handler = element_typed_row(field_site_at(cx, ip), read, index);
    requicken(cx, ip, handler, crate::dispatch_fast::rewrite::Why::quicken(proof));
}

/// The element row's host store (`set_index_miss`) of `value` at `object[key]` for
/// the record at `ip`: a hole, a symbol, a dense replacement or append, a typed array's number,
/// a plain string key or an index property; `false` stores nothing, which the general step takes.
fn index_write<const TYPED: bool>(
    cx: *mut LaneContext,
    vm: &mut Vm,
    ip: Ip,
    object: Value,
    key: Value,
    value: Value,
) -> bool {
    let stored = if TYPED {
        vm.typed_store_without_meta(object, key, value)
    } else {
        symbol_or_element_store(cx, vm, ip, object, key, value)
            || index_or_key_store(vm, object, key, value)
    };
    if !stored {
        return false;
    }
    // Appending an element or adding a property can allocate.
    note_allocation(vm);
    true
}

miss_projection! {
    /// `SetIndex` past the element row's dense arm (`protocol_misses::element::SET_INDEX`): the site's
    /// host store (`store_indexed`), which runs no guest code. A store it refuses takes the general step;
    /// the row keeps no host call so its dense store makes none.
    pub(crate) fn set_index_miss<TYPED: bool>(cx, r, ip, i, view) => store_indexed::<TYPED>(cx, r, ip, i)
}

/// `index_write` of the `SetIndex` record `i` at `ip`, which then quickens the record to its proved row when
/// the receiver keeps ordinary elements (`quicken_ordinary_store`).
fn store_indexed<const TYPED: bool>(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    i: &LaneInstruction,
) -> bool {
    let (object, key) = (r.get(Register::from_raw(i.b)), r.get(Register::from_raw(i.c)));
    let stored = index_write::<TYPED>(cx, unsafe { vm(cx) }, ip, object, key, r.get(Register::from_raw(i.a)));
    if stored {
        quicken_ordinary_store::<TYPED>(cx, ip, i, object);
    }
    stored
}

/// Subscribes the `SetIndex` record at `ip` to the integrity of the elements it stores through, so an
/// edge that breaks the ordinary-elements fact returns the record to its protocol row. `false` where the
/// running function has no lane view to retire the record's hint in.
fn subscribe_ordinary_store<const TYPED: bool>(cx: *mut LaneContext, ip: Ip) -> bool {
    // SAFETY: `cx` is the running lane's context, whose views live for the run.
    let views = unsafe { &*(*cx).views };
    let function = crate::dispatch_fast::running_function_in_lane(cx);
    let Some(view) = views.get(function as usize).and_then(super::program_store::derived_lane_view) else {
        return false;
    };
    // SAFETY: `ip` is a record of the running view.
    let pc = unsafe { super::this_trust::record_pc(cx, ip) } as u32;
    let hint: std::rc::Rc<dyn quench_runtime::code_dependencies::DependentCode> =
        view.retiring_hint(pc, element_protocol_row(false, TYPED));
    quench_runtime::tier_surface::subscribe_stamps(&[quench_runtime::code_dependencies::integrity_stamp()], &hint)
}

/// Quickens the `SetIndex` record at `ip` to its proved row once `object`, its receiver, proves ordinary
/// elements (`prove_ordinary_elements`). The row rests on the fact: the record subscribes to it
/// (`subscribe_integrity`), and each edge that breaks the fact returns the record to its protocol row.
fn quicken_ordinary_store<const TYPED: bool>(
    cx: *mut LaneContext,
    ip: Ip,
    i: &LaneInstruction,
    object: Value,
) {
    let registers = [i.b, i.c]
        .iter()
        .all(|&field| field <= quench_runtime::bytecode::REGISTER_MASK);
    // A record already on the proved row holds the fact and its subscription: a miss of that row (a key
    // its dense arm does not take) proves and subscribes nothing again.
    if !registers {
        return;
    }
    // SAFETY: `cx` is the running lane's context, whose views live for the run.
    let vm = unsafe { vm(cx) };
    if super::lane_frame::rests_on_ordinary(i) {
        note_clear_shape(vm, ip, i, object);
        return;
    }
    let Some(proof) = crate::dispatch_fast::proof::sites::prove_ordinary_elements(vm, object) else {
        return;
    };
    if !subscribe_ordinary_store::<TYPED>(cx, ip) {
        return;
    }
    // The site fact is the record's own word on its ordinary row (`ordinary_shape`): whatever another row
    // left there is cleared before the row that reads it is installed.
    // SAFETY: as `requicken`; `ip` is a live record of the running view.
    unsafe { (*ip.cast_mut()).mode = 0 };
    note_clear_shape(vm, ip, i, object);
    let row = lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, FLAG_ORDINARY, TYPED);
    requicken(cx, ip, row, crate::dispatch_fast::rewrite::Why::quicken(proof));
}

/// Keeps the shape of `object`, the receiver of the ordinary element write record `i` at `ip`, as the
/// record's site fact where the shape proves an added element's store free of hooks
/// (`Vm::lookup_clear_shape`), so the row adds to receivers of that shape in place
/// (`ElementFrame::lookup_clear_shape`). The first proved shape stays: a site keeps one.
fn note_clear_shape(vm: &Vm, ip: Ip, i: &LaneInstruction, object: Value) {
    if super::lane_frame::ordinary_shape(i) != 0 {
        return;
    }
    if let Some(shape) = vm.lookup_clear_shape(object) {
        // SAFETY: as `requicken`; the record's row reads the word only on its next run.
        unsafe { (*ip.cast_mut()).mode = u64::from(shape) };
    }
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
    vm.try_fill_record_hole(object, key, value)
        || vm.site_symbol_set(ip.addr(), object, key, value)
        || vm.try_replace_dense_element(object, key, value)
        || vm.try_append_dense_element(object, key, value)
        || vm.try_fill_dense_hole(object, key, value)
        || vm.try_site_symbol_set(ip.addr(), object, key, value)
        || vm.try_host_private_symbol_set(object, key, value)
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
        requicken_typed(cx, ip, false, vm.typed_array_kind(object));
    }
    stored
}
