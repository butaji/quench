//! Proving functions of sites facts: each performs the test that establishes its fact and returns
//! `Proved` only when it holds.

use super::*;
use crate::dispatch_fast::*;
use crate::dispatch_fast::field_read_rows::{base_miss_row, tier_miss_row};
use crate::dispatch_fast::name_resolution_misses::name_table_row;
use crate::dispatch_fast::quickening::{FieldSite, field_site_at};
use crate::dispatch_fast::window_and_frame_specialization::{
    frame_local_row, keeps_generic_local_row, local_record_kind,
};
use quench_runtime::bytecode::{FieldBase, Function, WideInstruction};
use quench_runtime::vm::OwnConstantProbe;

/// One unit marker per fact, each a `Fact`: the markers name what a proving function establishes.
macro_rules! facts {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Copy)]
            pub(crate) struct $name;
            impl Fact for $name {}
        )+
    };
}

facts! {
    /// A polymorphic site whose entries moved to the hash.
    HashedSite,
    /// A local slot's read whose site tier one entry answers (`local_field_handler`).
    LocalField,
    /// A private name's first read.
    PrivateFirstRead,
    /// A `length` read that takes function information.
    LengthInfo,
    /// A named first read that no other first-read form takes.
    OwnFirstRead,
    /// A string receiver's `length`.
    StringLength,
    /// A typed array, DataView, Map or Set receiver's `length`.
    TypedLength,
    /// A plain object's own `length` data slot.
    PlainOwnLength,
    /// A field miss whose base or tier names its row.
    FieldMissRow,
    /// A by-name load whose resolution is a table case.
    NameTable,
    /// A function whose call plan keeps a window scope.
    WindowScope,
    /// A declared name whose binding index is valid.
    DeclaredBinding,
    /// A by-name read whose name lands on the global object.
    NameLands,
    /// A tracked runtime's slot representations, which the plain store row defers to its tracked site.
    TrackedRepresentations,
    /// A layout whose storage form is narrow.
    NarrowLayout,
    /// A store to an array's own field, its layout and slot from the cell hint.
    CellStore,
    /// A record whose immediate sets its flag row.
    ImmediateFlag,
    /// A store form the site's hint fixes.
    StoreForm,
    /// A returning field read whose kind its function information selects.
    ReturningFieldKind,
    /// A returning field read whose row the site's tier selects.
    ReturningFieldRow,
    /// An own-field hint the record now holds.
    FieldHintBound,
    /// An own constant the probe found.
    OwnConstant,
    /// A read memo the site has just stored.
    ReadMemoStored,
    /// An element site whose kind has a native typed row.
    NativeTypedKind,
    /// A capture load that settles on a root binding.
    CaptureRoot,
    /// A nested read whose hops form a formed row.
    NestedFormed,
    /// A local whose record keeps no generic row.
    FrameLocal,
    /// An element store's receiver whose elements are ordinary (writable, extensible, non-exotic, no
    /// element facts that block a store), which its proved row writes through.
    OrdinaryElements,
}

/// The site's entries moved to the hash (`row_polymorphic_miss`).
pub(crate) fn prove_hashed_site(cx: *mut LaneContext, i: &LaneInstruction) -> Option<Proved<HashedSite>> {
    unsafe { vm(cx) }.field_site_hashed(i.c).then(Proved::holds)
}

/// The local field row of a local slot's read (`local_field_handler`).
pub(crate) fn prove_local_field(cx: *mut LaneContext, i: &LaneInstruction) -> Option<(LaneRow, Proved<LocalField>)> {
    let row = local_field_handler(cx, i)?;
    Some((row, Proved::holds()))
}

/// A private name's first read, whose base is not the nested one.
pub(crate) fn prove_private_first(cx: *mut LaneContext, i: &LaneInstruction) -> Option<Proved<PrivateFirstRead>> {
    let vm = unsafe { vm(cx) };
    (vm.is_private_name(i.imm()) && i.b != FieldBase::NESTED).then(Proved::holds)
}

/// A `length` read that takes function information (`reads_function_info`).
pub(crate) fn prove_length_info(vm: &Vm, i: &LaneInstruction) -> Option<Proved<LengthInfo>> {
    (vm.reads_function_info(i.imm()) && i.imm() == vm.atom.length).then(Proved::holds)
}

/// A named first read that is neither a local, a private name nor a function-information read.
pub(crate) fn prove_own_first(vm: &Vm, i: &LaneInstruction) -> Option<Proved<OwnFirstRead>> {
    let local = FieldBase(i.b).local_index().is_some();
    let private = vm.is_private_name(i.imm()) && i.b != FieldBase::NESTED;
    let info = vm.reads_function_info(i.imm()) && i.imm() == vm.atom.length;
    (!local && !private && !info).then(Proved::holds)
}

/// A string receiver's `length`.
pub(crate) fn prove_string_length(vm: &Vm, receiver: Value) -> Option<Proved<StringLength>> {
    vm.heap_reads().is_string(receiver).then(Proved::holds)
}

/// A typed receiver's `length` (`length_read`).
pub(crate) fn prove_typed_length(vm: &mut Vm, receiver: Value) -> Option<Proved<TypedLength>> {
    crate::dispatch_fast::nested_reads::length_read(vm, receiver).is_some().then(Proved::holds)
}

/// A plain object's own `length` data slot, read by a register base.
pub(crate) fn prove_plain_own_length(cx: *mut LaneContext, i: &LaneInstruction, receiver: Value) -> Option<Proved<PlainOwnLength>> {
    let vm = unsafe { vm(cx) };
    let hit = vm.primary_own_field_hit(unsafe { &*(*cx).code }, receiver, i.c).is_some();
    (hit && FieldBase(i.b).register_index().is_some() && i.b != FieldBase::NESTED).then(Proved::holds)
}

/// The row a field miss takes from its base, else from its site's tier (`base_miss_row`, `tier_miss_row`).
pub(crate) fn prove_field_miss_row(
    cx: *mut LaneContext,
    ip: Ip,
    at: FieldSite,
    i: &LaneInstruction,
    base: Option<Value>,
    tier: FieldSiteTier,
) -> Option<(LaneRow, Proved<FieldMissRow>)> {
    let row = base_miss_row(cx, at, i, base).or_else(|| tier_miss_row(cx, ip, at, i, base, tier))?;
    Some((row, Proved::holds()))
}

/// The table row a by-name load's resolution takes (`name_table_row`).
pub(crate) fn prove_name_table(
    cx: *mut LaneContext,
    atom: u32,
    load: quench_runtime::staged::NameLoad,
) -> Option<(LaneRow, Proved<NameTable>)> {
    let row = name_table_row(crate::dispatch_fast::script_call_rows::name_resolution(cx, atom), load)?;
    Some((row, Proved::holds()))
}

/// The running function keeps a window scope (`holds_window_scope`).
pub(crate) fn prove_window_scope(cx: *mut LaneContext) -> Option<Proved<WindowScope>> {
    let code = unsafe { &*(*cx).code };
    code.function_get(running_function_in_lane(cx) as usize)
        .is_some_and(|body| body.call_plan(code).holds_window_scope())
        .then(Proved::holds)
}

/// A declared name's binding index, which the global lexical bindings never move.
pub(crate) fn prove_declared_binding(vm: &Vm, atom: u32) -> Option<(u16, Proved<DeclaredBinding>)> {
    let index = u16::try_from(vm.realm.binding_index(atom)?).ok()?;
    (index != NO_CALL_LINK).then(|| (index, Proved::holds()))
}

/// A by-name read whose name lands on the global object (`settle_name_record`).
pub(crate) fn prove_name_lands(lands: bool) -> Option<Proved<NameLands>> {
    lands.then(Proved::holds)
}

/// The script's slot representations are tracked (`tracks_slot_representations`).
pub(crate) fn prove_tracked_representations(script: *mut LaneContext) -> Option<Proved<TrackedRepresentations>> {
    unsafe { vm(script) }.heap_reads().tracks_slot_representations().then(Proved::holds)
}

/// A layout whose storage form is narrow.
pub(crate) fn prove_narrow_layout(layout: u32) -> Option<Proved<NarrowLayout>> {
    let form = quench_runtime::tier_surface::layouts::auxiliary(layout) & quench_runtime::value_vec::STORAGE_FORM;
    (form == quench_runtime::value_vec::NARROW_FORM).then(Proved::holds)
}

/// A store to an array's own field the VM stored, with its layout and slot (`cell_own_hint`).
pub(crate) fn prove_cell_store(
    script: *mut LaneContext,
    ip: Ip,
    object: Value,
    site: u16,
    stored: bool,
    this_store: bool,
) -> Option<((u32, u16), Proved<CellStore>)> {
    if !stored || this_store || holds_loop_site(ip) {
        return None;
    }
    let vm = unsafe { vm(script) };
    if vm.heap_reads().record_array(object).is_none() || vm.heap_reads().tracks_slot_representations() {
        return None;
    }
    let cell = vm.cell_own_hint(object, site)?;
    Some((cell, Proved::holds()))
}

/// The row an immediate's flag selects, of the `set` or `clear` flag row (`generated_row`'s flag row).
pub(crate) fn prove_flag_row(i: &LaneInstruction, set: LaneRow, clear: LaneRow) -> (LaneRow, Proved<ImmediateFlag>) {
    let row = if i.imm() != 0 { set } else { clear };
    (row, Proved::holds())
}

/// The store form's row for the site's hint (`store_formed_handler`).
pub(crate) fn prove_store_form<const OP: u16>(script: *mut LaneContext, ip: Ip, form: usize) -> Option<(LaneRow, Proved<StoreForm>)> {
    let row = crate::dispatch_fast::field_sites::store_formed_handler::<OP>(field_site_at(script, ip), form)?;
    Some((row, Proved::holds()))
}

/// The returning read's first-run kind, where the record still holds its first-run row.
///
/// # Safety
/// `cx` is the running lane's context and `entry` the view's first record.
pub(crate) unsafe fn prove_first_run<const LEAF: u8>(cx: *mut LaneContext, entry: Ip) -> Option<(LaneRow, Proved<ReturningFieldKind>)> {
    let first_run = lane_row!(crate::dispatch_fast::read_memo_rows::row_returning_field_first::<LEAF>; LEAF).kind();
    if unsafe { quench_runtime::vm::engine_types::record_kind(entry, entry) } != first_run {
        return None;
    }
    let vm = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    let row = crate::dispatch_fast::read_memos::returning_field_first_kind::<LEAF>(vm, code, unsafe { &*entry });
    Some((row, Proved::holds()))
}

/// The returning read's row for its kind, the row a returning field read's first run selects (`row_returning_field_first`).
pub(crate) fn prove_returning_first<const LEAF: u8>(cx: *mut LaneContext, i: &LaneInstruction) -> (LaneRow, Proved<ReturningFieldKind>) {
    let vm = unsafe { vm(cx) };
    let code = unsafe { &*(*cx).code };
    (crate::dispatch_fast::read_memos::returning_field_first_kind::<LEAF>(vm, code, i), Proved::holds())
}

/// The returning field row a miss moves its record to (`returning_field_row`).
pub(crate) fn prove_returning_field_row<const LEAF: u8>(
    cx: *mut LaneContext,
    r: Registers,
    i: &LaneInstruction,
) -> Option<(LaneRow, Proved<ReturningFieldRow>)> {
    let row = crate::dispatch_fast::read_memo_rows::returning_field_row::<LEAF>(cx, r, i)?;
    Some((row, Proved::holds()))
}

/// Binds the own-field hint of a record to `hint` (`set_field_hint`), the hint its row reads.
pub(crate) fn bind_field_hint(cx: *mut LaneContext, ip: Ip, hint: quench_runtime::vm::FieldCache) -> Proved<FieldHintBound> {
    set_field_hint(cx, ip, hint);
    Proved::holds()
}

/// The own constant the probe found (`OwnConstantProbe::Constant`).
pub(crate) fn prove_own_constant(probe: OwnConstantProbe) -> Option<(u16, Proved<OwnConstant>)> {
    match probe {
        OwnConstantProbe::Constant(index) => Some((index, Proved::holds())),
        _ => None,
    }
}

/// Holds `memo` for its call record `site` in the slot the site already holds
/// (`CallOperand::memo`), or in a new slot, which the table clears to make room for when full.
pub(crate) fn store_memo_proved(memos: &mut Vec<ReadMemo>, site: Ip, memo: ReadMemo) -> Proved<ReadMemoStored> {
    if memos.len() == crate::dispatch_fast::read_memo_rows::READ_MEMOS {
        crate::dispatch_fast::retire_read_memos(memos);
    }
    // SAFETY: `site` is a call record (`Op::makes_script_call`) of the running view, whose operand is
    // `call`, written as `requicken` writes it.
    unsafe { (*site.cast_mut()).operand.call.memo = memos.len() as u32 };
    memos.push(memo);
    Proved::holds()
}
    Proved::holds()
}

/// The element kind's native typed row index (`native_kind_index`).
pub(crate) fn prove_typed_kind(kind: Option<TypedArrayKind>) -> Option<(u32, Proved<NativeTypedKind>)> {
    let index = kind.and_then(quench_runtime::staged::typed_elements::native_kind_index)?;
    Some((index, Proved::holds()))
}

/// A capture load whose walk settles on a root binding (`capture_settles_on_root`).
pub(crate) fn prove_capture_root(cx: *mut LaneContext, depth: u16) -> Option<Proved<CaptureRoot>> {
    capture_settles_on_root(cx, depth).then(Proved::holds)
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
) -> Option<(LaneRow, Proved<NestedFormed>)> {
    let row = unsafe { crate::dispatch_fast::nested_reads::formed_nested_handler(cx, r, ip, base, second_layout) }?;
    Some((row, Proved::holds()))
}

/// The frame-local row of a local record that keeps no generic row (`frame_local_row`).
pub(crate) fn prove_frame_local(
    function: &Function,
    record: &RecordDraft,
    instruction: WideInstruction,
    dynamic_scope: bool,
) -> Option<(LaneRow, Proved<FrameLocal>)> {
    let (load, env_row) = local_record_kind(record, instruction)?;
    if keeps_generic_local_row(function, record.imm() as usize, load, env_row, dynamic_scope) {
        return None;
    }
    Some((frame_local_row(load), Proved::holds()))
}

/// The receiver `base` of an element store whose elements are ordinary (`Heap::holds_ordinary_elements`): the
/// proof a proved store row is quickened on, made at the store's miss edge.
pub(crate) fn prove_ordinary_elements(vm: &Vm, base: Value) -> Option<Proved<OrdinaryElements>> {
    vm.heap_reads().holds_ordinary_elements(base).then(Proved::holds)
}
