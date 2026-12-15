//! Proving functions of sites facts: each performs the engine's lookup or read and hands its answer to the edge, which
//! returns `Proven` only when the fact holds. Recording a hint or a memo is an action, not a fact: it acts, and the
//! row it installs is taken with `Why::INSTALL`.

use super::*;
use crate::dispatch_fast::*;
use crate::dispatch_fast::edge_reads::EdgeReads;
use crate::dispatch_fast::field_read_rows::{base_miss_row, tier_miss_row};
use crate::dispatch_fast::name_resolution_misses::name_table_row;
use crate::dispatch_fast::quickening::{FieldSite, field_site_at};
use crate::dispatch_fast::window_and_frame_specialization::{
    frame_local_row, keeps_generic_local_row, local_record_kind,
};
use quench_edge::{self as edge, Found, prove_found, prove_found_present};
use quench_edge::{
    CaptureRootTable, DeclaredBindingTable, FieldMissTable, FrameLocalTable, LocalFieldTable, NameTable,
    NativeTypedTable, NestedTable, OwnConstantTable, PlainOwnLengthTable, ReturningKindTable, ReturningRowTable,
    StoreFormTable, WindowScopeTable,
};
use quench_edge::{CellStore, ImmediateFlag, LengthInfo, NarrowLayout, OrdinaryElements, OwnFirstRead,
    PrivateFirstRead, StringLength, TrackedRepresentations, TypedLength, HashedSite, NameLands};
use quench_runtime::bytecode::{FieldBase, Function, WideInstruction};
use quench_edge::LayoutId;
use quench_runtime::vm::OwnConstantProbe;

/// The site's entries moved to the hash (`row_polymorphic_miss`).
pub(crate) fn prove_hashed_site(cx: *mut LaneContext, i: &LaneInstruction) -> Option<Proven<HashedSite>> {
    edge::prove_hashed_site(&EdgeReads(unsafe { vm(cx) }), i.c)
}

/// The local field row of a local slot's read (`local_field_handler`).
pub(crate) fn prove_local_field(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proven<Found<LocalFieldTable>>)> {
    prove_found(i.c as u32, local_field_handler(cx, i))
}

/// A private name's first read, whose base is not the nested one.
pub(crate) fn prove_private_first(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> Option<Proven<PrivateFirstRead>> {
    edge::prove_private_first_read(&EdgeReads(unsafe { vm(cx) }), (i.imm(), i.b == FieldBase::NESTED))
}

/// A `length` read that takes function information (`reads_function_info`).
pub(crate) fn prove_length_info(vm: &Vm, i: &LaneInstruction) -> Option<Proven<LengthInfo>> {
    edge::prove_length_info(&EdgeReads(vm), i.imm())
}

/// A named first read that is neither a local, a private name nor a function-information read.
pub(crate) fn prove_own_first(vm: &Vm, i: &LaneInstruction) -> Option<Proven<OwnFirstRead>> {
    let local = FieldBase(i.b).local_index().is_some();
    edge::prove_own_first_read(&EdgeReads(vm), (i.imm(), local, i.b == FieldBase::NESTED))
}

/// A string receiver's `length`.
pub(crate) fn prove_string_length(vm: &Vm, receiver: Value) -> Option<Proven<StringLength>> {
    edge::prove_string_length(&EdgeReads(vm), receiver.to_bits())
}

/// A typed receiver's `length` (`length_read`).
pub(crate) fn prove_typed_length(vm: &Vm, receiver: Value) -> Option<Proven<TypedLength>> {
    edge::prove_typed_length(&EdgeReads(vm), receiver.to_bits())
}

/// A plain object's own `length` data slot, read by a register base.
pub(crate) fn prove_plain_own_length(
    cx: *mut LaneContext,
    i: &LaneInstruction,
    receiver: Value,
) -> Option<Proven<Found<PlainOwnLengthTable>>> {
    let vm = unsafe { vm(cx) };
    let hit = vm.primary_own_field_hit(unsafe { &*(*cx).code }, receiver, i.c).is_some();
    let holds = (hit && FieldBase(i.b).register_index().is_some() && i.b != FieldBase::NESTED).then_some(());
    prove_found(i.c as u32, holds).map(|(_, proof)| proof)
}

/// The row a field miss takes from its base, else from its site's tier (`base_miss_row`, `tier_miss_row`).
pub(crate) fn prove_field_miss_row(
    cx: *mut LaneContext,
    ip: Ip,
    at: FieldSite,
    i: &LaneInstruction,
    base: Option<Value>,
    tier: FieldSiteTier,
) -> Option<(LaneRow, Proven<Found<FieldMissTable>>)> {
    let row = base_miss_row(cx, at, i, base).or_else(|| tier_miss_row(cx, ip, at, i, base, tier));
    prove_found(i.c as u32, row)
}

/// The table row a by-name load's resolution takes (`name_table_row`).
pub(crate) fn prove_name_table(
    cx: *mut LaneContext,
    atom: Atom,
    load: quench_runtime::staged::NameLoad,
) -> Option<(LaneRow, Proven<Found<NameTable>>)> {
    let row = name_table_row(crate::dispatch_fast::script_call_rows::name_resolution(cx, atom), load);
    prove_found(atom.raw(), row)
}

/// The running function keeps a window scope (`holds_window_scope`).
pub(crate) fn prove_window_scope(cx: *mut LaneContext) -> Option<Proven<Found<WindowScopeTable>>> {
    let code = unsafe { &*(*cx).code };
    let function = running_function_in_lane(cx);
    let holds = code
        .function_get(function as usize)
        .is_some_and(|body| body.call_plan(code).holds_window_scope())
        .then_some(());
    prove_found(function, holds).map(|(_, proof)| proof)
}

/// A declared name's binding index, which the global lexical bindings never move.
pub(crate) fn prove_declared_binding(
    vm: &Vm,
    atom: Atom,
) -> Option<(u16, Proven<Found<DeclaredBindingTable>>)> {
    let index = u16::try_from(vm.realm.binding_index(atom)?).ok().filter(|&index| index != NO_CALL_LINK);
    prove_found(atom.raw(), index)
}

/// A by-name read whose name lands on the global object (`settle_name_record`).
pub(crate) fn prove_name_lands(lands: bool) -> Option<Proven<NameLands>> {
    edge::prove_name_lands(lands)
}

/// The script's slot representations are tracked (`tracks_slot_representations`).
pub(crate) fn prove_tracked_representations(script: *mut LaneContext) -> Option<Proven<TrackedRepresentations>> {
    edge::prove_tracked_representations(&EdgeReads(unsafe { vm(script) }), ())
}

/// A layout whose storage form is narrow.
pub(crate) fn prove_narrow_layout(vm: &Vm, layout: u32) -> Option<Proven<NarrowLayout>> {
    edge::prove_narrow_layout(&EdgeReads(vm), layout)
}

/// A store to an array's own field the VM stored, with its layout and slot (`cell_own_hint`).
pub(crate) fn prove_cell_store(
    script: *mut LaneContext,
    ip: Ip,
    object: Value,
    site: u16,
    stored: bool,
    this_store: bool,
) -> Option<((u32, u16), Proven<CellStore>)> {
    let admissible = stored && !this_store && !holds_loop_site(ip);
    edge::prove_cell_store(&EdgeReads(unsafe { vm(script) }), (object.to_bits(), site), admissible)
}

/// The row an immediate's flag selects, of the `set` or `clear` flag row (`generated_row`'s flag row).
pub(crate) fn prove_flag_row(
    i: &LaneInstruction,
    set: LaneRow,
    clear: LaneRow,
) -> (LaneRow, Proven<ImmediateFlag>) {
    let proof = edge::prove_immediate_flag(i.imm());
    let row = if proof.fact().set { set } else { clear };
    (row, proof)
}

/// The store form's row for the site's hint (`store_formed_handler`).
pub(crate) fn prove_store_form<const OP: u16>(
    script: *mut LaneContext,
    ip: Ip,
    form: usize,
) -> Option<(LaneRow, Proven<Found<StoreFormTable>>)> {
    let row = crate::dispatch_fast::field_sites::store_formed_handler::<OP>(field_site_at(script, ip), form);
    prove_found(form as u32, row)
}

/// The returning read's first-run kind, where the record still holds its first-run row.
///
/// # Safety
/// `cx` is the running lane's context and `entry` the view's first record.
pub(crate) unsafe fn prove_first_run<const LEAF: u8>(
    cx: *mut LaneContext,
    entry: Ip,
) -> Option<(LaneRow, Proven<Found<ReturningKindTable>>)> {
    let first_run = lane_row!(crate::dispatch_fast::read_memo_rows::row_returning_field_first::<LEAF>; LEAF).kind();
    if unsafe { quench_runtime::vm::engine_types::record_kind(entry, entry) } != first_run {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    let row = crate::dispatch_fast::read_memos::returning_field_first_kind::<LEAF>(vm, code, unsafe { &*entry });
    prove_found(u32::from(LEAF), Some(row))
}

/// The returning read's row for its kind, the row a returning field read's first run selects
/// (`row_returning_field_first`). Every first run has one, so the proof is always made.
pub(crate) fn prove_returning_first<const LEAF: u8>(
    cx: *mut LaneContext,
    i: &LaneInstruction,
) -> (LaneRow, Proven<Found<ReturningKindTable>>) {
    let vm = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    let row = crate::dispatch_fast::read_memos::returning_field_first_kind::<LEAF>(vm, code, i);
    prove_found_present(u32::from(LEAF), row)
}

/// The returning field row a miss moves its record to (`returning_field_row`).
pub(crate) fn prove_returning_field_row<const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proven<Found<ReturningRowTable>>)> {
    let row = crate::dispatch_fast::read_memo_rows::returning_field_row::<LEAF>(cx, r, i);
    prove_found(u32::from(LEAF), row)
}

/// Binds the own-field hint of a record to `hint` (`set_field_hint`), the hint its row reads: an action.
pub(crate) fn bind_field_hint(cx: *mut LaneContext, ip: Ip, hint: quench_runtime::vm::FieldCache) {
    set_field_hint(cx, ip, hint);
}

/// The own constant the probe found (`OwnConstantProbe::Constant`).
pub(crate) fn prove_own_constant(probe: OwnConstantProbe) -> Option<(u16, Proven<Found<OwnConstantTable>>)> {
    let OwnConstantProbe::Constant(index) = probe else {
        return None;
    };
    prove_found(u32::from(index), Some(index))
}

/// Holds `memo` for its call record `site` in the slot the site already holds
/// (`CallOperand::memo`), or in a new slot, which the table clears to make room for when full: an action.
pub(crate) fn store_memo(memos: &mut Vec<ReadMemo>, site: Ip, memo: ReadMemo) {
    if memos.len() == crate::dispatch_fast::read_memo_rows::READ_MEMOS {
        crate::dispatch_fast::retire_read_memos(memos);
    }
    // SAFETY: `site` is a call record (`Op::makes_script_call`) of the running view, whose operand is
    // `call`, written as `requicken` writes it.
    unsafe { (*site.cast_mut()).operand.call.memo = memos.len() as u32 };
    memos.push(memo);
}

/// The element kind's native typed row index (`native_kind_index`), keyed by the kind.
pub(crate) fn prove_typed_kind(kind: Option<TypedArrayKind>) -> Option<(u32, Proven<Found<NativeTypedTable>>)> {
    let kind = kind?;
    prove_found(kind as u32, quench_runtime::staged::typed_elements::native_kind_index(kind))
}

/// A capture load whose walk settles on a root binding (`capture_settles_on_root`).
pub(crate) fn prove_capture_root(cx: *mut LaneContext, depth: u16) -> Option<Proven<Found<CaptureRootTable>>> {
    let holds = capture_settles_on_root(cx, depth).then_some(());
    prove_found(u32::from(depth), holds).map(|(_, proof)| proof)
}

/// The formed nested row of a read's second hop (`formed_nested_handler`).
///
/// # Safety
/// As `formed_nested_handler`.
pub(crate) unsafe fn prove_nested_formed(
    cx: *mut LaneContext,
    r: Registers,
    ip: Ip,
    base: FieldBase,
    second_layout: u32,
) -> Option<(LaneRow, Proven<Found<NestedTable>>)> {
    let row = unsafe {
        crate::dispatch_fast::nested_reads::formed_nested_handler(cx, r, ip, base, LayoutId::from_raw(second_layout))
    };
    prove_found(second_layout, row)
}

/// The frame-local row of a local record that keeps no generic row (`frame_local_row`).
pub(crate) fn prove_frame_local(
    function: &Function,
    record: &RecordDraft,
    instruction: WideInstruction,
    dynamic_scope: bool,
) -> Option<(LaneRow, Proven<Found<FrameLocalTable>>)> {
    let row = local_record_kind(record, instruction).and_then(|(load, env_row)| {
        let generic = keeps_generic_local_row(function, record.imm() as usize, load, env_row, dynamic_scope);
        (!generic).then(|| frame_local_row(load))
    });
    prove_found(record.imm() as u32, row)
}

/// The receiver `base` of an element store whose elements are ordinary: the proof a proved store row is quickened on,
/// made at the store's miss edge.
pub(crate) fn prove_ordinary_elements(vm: &Vm, base: Value) -> Option<Proven<OrdinaryElements>> {
    edge::prove_ordinary_elements(&EdgeReads(vm), base.to_bits())
}
