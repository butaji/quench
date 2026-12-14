//! dispatch_fast: field sites.
#![allow(unused_imports)]
use super::*;
use quench_runtime::vm::engine_types::LeafRow;

#[path = "field_sites/own_forms.rs"]
mod own_forms;
pub(crate) use own_forms::{
    own_form_index, own_formed_handler, own_site_form, own_site_this,
};

/// Own-field site numbers per storage form: the `this` and register sites of one form (`own_site`).
const SITES_PER_FORM: u8 = 2;
/// `OWN_FORMS` indices `own_form_index` names: an arena run of a plain hint, extras, packed inline
/// values, a narrow run, and the hinted forms.
const PLAIN_TAGGED_FORM_INDEX: usize = 6;
const EXTRAS_TAGGED_FORM_INDEX: usize = 7;
const INLINE_FORM_INDEX: usize = 3;
const HINTED_TAGGED_FORM_INDEX: usize = 8;
const NARROW_FORM_INDEX: usize = 5;
/// Offsets past `OWN_FORMS` of the site indices `own_site_form` names beyond the table.
const TAGGED_SLOTS_OFFSET: usize = 7;
const UNFORMED_OFFSET: usize = 31;
const EXTRAS_OFFSET: usize = 32;
const EXTRAS_TAGGED_OFFSET: usize = 33;
/// Hops of a nested read, each of two storage-form classes (`nested_hop_class`).
const NESTED_HOP_CLASSES: usize = 2;
/// Arguments of the two-argument Math call sites (`math_arity`).
pub(super) const MATH_CALL2_ARITY: usize = 2;

/// The value the primary own entry of site `site` reads in `object`, in whatever storage form
/// the object keeps it: the site row (`primary_own_field_hit`) reads arena runs and packed
/// values; an object whose values a collection narrowed (`NARROW_FORM`) is read through the
/// entry formed to its word (`form_hint`), so its record settles on the narrow handler instead
/// of missing on every read.
#[inline(always)]
pub(super) fn own_entry_hit(
    vm: &mut Vm,
    code: &ResidualProgram,
    object: Value,
    site: u16,
) -> Option<Value> {
    if let Some(value) = vm.primary_own_field_hit(code, object, site) {
        return Some(value);
    }
    let entry = vm.field_cache_entry(site);
    let receiver = vm.heap_reads().record_object_value(object)?;
    if entry.holder != quench_runtime::vm::NO_FIELD_HOLDER
        || receiver.exact_shape() != entry.receiver
    {
        return None;
    }
    vm.own_field_hint_hit::<HINTED_FORM>(vm.form_hint(entry, object), receiver)
}

/// The native kind index a typed site fixes (`TYPED_KIND_SITES`), `None` for any other site.
pub(crate) const fn typed_site_kind(site: u8) -> Option<u32> {
    let mut index = 0;
    while index < TYPED_KIND_SITES.len() {
        if TYPED_KIND_SITES[index] == site {
            return Some(index as u32);
        }
        index += 1;
    }
    None
}

/// Every generated row the field-site pickers return, which `project_site` finds by its image: the typed
/// element rows of each native kind, each store opcode's plain row and one row per storage form, the
/// nested reads of each pair of hop classes and the general reads of `this` and of a register.
const FIELD_FORMS: &[LaneRow] = &[
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[0]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[1]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[2]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[3]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[4]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[5]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[6]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[7]),
    lane_row!(generated_row; ELEMENT_READ, ACC_NONE, TYPED_KIND_SITES[8]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[0]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[1]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[2]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[3]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[4]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[5]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[6]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[7]),
    lane_row!(generated_row; ELEMENT_WRITE, ACC_NONE, TYPED_KIND_SITES[8]),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_FLAT)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_INLINE)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_EXTRAS)),
    lane_row!(generated_row; FIELD_STORE, ACC_NONE, own_site(this_store_op(FIELD_STORE), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_FLAT)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_INLINE)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_EXTRAS)),
    lane_row!(generated_row; FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(FIELD_STORE_STRICT), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_FLAT)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_EXTRAS)),
    lane_row!(generated_row; THIS_FIELD_STORE, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, FLAG_UNREAD),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_FLAT)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_INLINE)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_EXTRAS)),
    lane_row!(generated_row; THIS_FIELD_STORE_STRICT, ACC_NONE, own_site(this_store_op(THIS_FIELD_STORE_STRICT), STORE_EXTRAS_INLINE)),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[0][0]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[0][1]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[1][0]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, NESTED_HOP_SITES[1][1]),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_THIS),
    lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, GENERAL_REGISTER),
];

/// The field form whose image is generated row `op` at no accumulator and site fact `site`
/// (`FIELD_FORMS`); `None` where no such form is listed.
const fn project_site(op: u16, site: u8) -> Option<LaneRow> {
    let mut k = 0;
    while k < FIELD_FORMS.len() {
        let row = FIELD_FORMS[k];
        if let Some(LeafRow::Generated { op: row_op, acc: ACC_NONE, flag }) = row.kind().leaf()
            && row_op == op
            && flag == site
        {
            return Some(row);
        }
        k += 1;
    }
    None
}

/// The field form `project_site` projects `op` and `site` to: a picker names only listed forms.
const fn field_form(op: u16, site: u8) -> LaneRow {
    match project_site(op, site) {
        Some(row) => row,
        None => panic!("a field form of FIELD_FORMS"),
    }
}

/// The typed keyed read or write row of the native kind at `index`, whose site fixes the kind.
pub(crate) const fn element_typed_row(read: bool, index: u32) -> LaneRow {
    let op = if read { ELEMENT_READ } else { ELEMENT_WRITE };
    field_form(op, TYPED_KIND_SITES[index as usize])
}

/// The typed array kind the element record at `pc` of `view` observed, where its row is a typed
/// element row (`requicken_typed`); `None` for any other record.
#[unsafe(export_name = "quench_lane_typed_element_kind")]
pub(crate) fn typed_element_kind(view: &LaneView, pc: usize) -> Option<TypedArrayKind> {
    if pc >= view.records.len() {
        return None;
    }
    let kind = view.records.kind(pc);
    // SAFETY: `pc` names a record of the view.
    let record = unsafe { &*view.records.base().add(pc) };
    (is_typed_element_row(kind, true) || is_typed_element_row(kind, false))
        // SAFETY: a typed element record's immediate is its native kind's index (`requicken_typed`).
        .then(|| {
            quench_runtime::staged::typed_elements::native_kind_at(unsafe { record.operand.imm })
                .kind
        })
}
const _: [fn(&quench_runtime::vm::engine_types::LaneView, usize) -> Option<quench_runtime::tier_surface::TypedArrayKind>; 2] = [typed_element_kind, crate::compiled::lane_interface::typed_element_kind];

/// Whether `kind` is the kind of a typed keyed read row (`read`) or write row, of any native kind
/// (`element_typed_row`): its image is that opcode at a typed kind's site.
pub(crate) fn is_typed_element_row(kind: RowKind, read: bool) -> bool {
    let op = if read { ELEMENT_READ } else { ELEMENT_WRITE };
    matches!(kind.leaf(), Some(LeafRow::Generated { op: row_op, acc: ACC_NONE, flag })
        if row_op == op && TYPED_KIND_SITES.contains(&flag))
}

/// The opcode of the catalog's named field store of `receiver`, strict or not (`Op::field_store`),
/// whose generated row (`generated_row`) a store record runs: its hint as a layout store.
pub(super) const fn field_store_opcode(receiver: StoreReceiver, strict: bool) -> u16 {
    Op::field_store_with(FieldStore { receiver, strict }) as u16
}

/// The generated own-field store (`generated_row` of the store opcode) of a store record whose
/// receiver and strictness `store` names.
pub(super) const fn field_store_row(store: FieldStore) -> LaneRow {
    field_form(field_store_opcode(store.receiver, store.strict), FLAG_UNREAD)
}

/// Whether store opcode `op` takes `this` as its receiver (`THIS_FIELD_STORE`, `THIS_FIELD_STORE_STRICT`).
pub(super) const fn this_store_op(op: u16) -> bool {
    op == THIS_FIELD_STORE || op == THIS_FIELD_STORE_STRICT
}

/// Whether site `site` is a store's own-field instance (`store_formed_handler`), of either form and receiver.
pub(crate) const fn store_formed_site(site: u8) -> bool {
    site == own_site(false, STORE_FLAT)
        || site == own_site(true, STORE_FLAT)
        || site == own_site(false, STORE_INLINE)
        || site == own_site(true, STORE_INLINE)
        || site == own_site(false, STORE_EXTRAS)
        || site == own_site(true, STORE_EXTRAS)
        || site == own_site(false, STORE_EXTRAS_INLINE)
        || site == own_site(true, STORE_EXTRAS_INLINE)
        || site == CELL_STORE_SITE
}

/// The store row of opcode `OP` at the instance of the storage form `form` (`own_form_index`): the flat run's
/// (`1` untagged, `6` tagged, one instance since a store writes the same word either way), packed inline
/// values' or the run behind extras (`7`). Narrow runs have none: their stores stay plain.
pub(super) fn store_formed_handler<const OP: u16>(form: usize) -> Option<LaneRow> {
    let fact = match form {
        PLAIN_TAGGED_FORM_INDEX => STORE_FLAT,
        INLINE_FORM_INDEX => STORE_INLINE,
        EXTRAS_TAGGED_FORM_INDEX => STORE_EXTRAS,
        HINTED_TAGGED_FORM_INDEX => STORE_EXTRAS_INLINE,
        _ => return None,
    };
    project_site(OP, own_site(this_store_op(OP), fact))
}

/// Requickens the plain own-field store of `script`'s record at `ip` to the instance of its hint's storage
/// form (`store_formed_handler`), the hint `layout` the store just matched (`in_row`) or a VM store set. The arena that
/// keeps slot representations (`tracks_slot_representations`) leaves a store plain: its tracked site owns it.
#[inline(never)]
pub(crate) fn requicken_store_form<const OP: u16>(script: *mut LaneContext, ip: Ip, layout: u32, in_row: bool) {
    if unsafe { vm(script) }
        .heap_reads()
        .tracks_slot_representations()
    {
        return;
    }
    let form = own_form_index(Some(layout));
    // Values behind extras are an object record's (a Lua object with a metatable) or a cell's (a
    // table with named keys): only a store the row itself made proves the record's, whose instance
    // then holds; a cell's store the VM made keeps the plain row.
    if !in_row && (form == EXTRAS_TAGGED_FORM_INDEX || form == HINTED_TAGGED_FORM_INDEX) {
        return;
    }
    if let Some(handler) = store_formed_handler::<OP>(form) {
        requicken(script, ip, handler);
    }
}

/// The site fact (`generated_row`'s `FLAG`) of an own-field read of `this` (else of a register) whose
/// hint fixes form `OWN_FORMS[form]`. Zero is no site: the row reads it as unread.
pub(super) const fn own_site(this: bool, form: usize) -> u8 {
    1 + (form as u8) * SITES_PER_FORM + this as u8
}

/// Whether site `site` is a read through a prototype hint.
pub(crate) const fn held_site(site: u8) -> bool {
    site == HELD_SITE_THIS || site == HELD_SITE_REGISTER || held_other_site(site)
}

/// Whether site `site` reads `this` or a register as its record says at run time, not as a
/// site fact: a cold row kept to one instantiation for both bases.
pub(crate) const fn runtime_base(site: u8) -> bool {
    site == HELD_OTHER_THIS || site == INHERITED_OTHER_THIS || entry_site(site)
}

pub(crate) const fn own_constant_site(site: u8) -> bool {
    site == OWN_CONSTANT_REGISTER
}

pub(crate) const fn length_site(site: u8) -> bool {
    site == ARRAY_LENGTH_SITE || site == STRING_LENGTH_SITE
}

pub(crate) const fn host_read_site(site: u8) -> bool {
    site == TYPED_LENGTH_SITE || site == GEOMETRY_SITE
}

pub(crate) const fn getter_site(site: u8) -> bool {
    site == GETTER_THIS || site == GETTER_REGISTER
}

/// Whether site `site` is a nested read, `NESTED_SITE` or one of its formed instances.
pub(crate) const fn nested_site(site: u8) -> bool {
    site == NESTED_SITE
        || site == NESTED_FLAT_FLAT
        || site == NESTED_FLAT_INLINE
        || site == NESTED_INLINE_FLAT
        || site == NESTED_INLINE_INLINE
}

/// The storage form each hop of nested site `site` fixes, the record's hint's first: a flat run
/// (`Form::Arena`) or packed inline values (`Form::Packed`) as its instance names; `Form::Either`
/// where it names none (`NESTED_SITE`).
pub(crate) const fn nested_hop_forms(site: u8) -> [Form; 2] {
    if site == NESTED_FLAT_FLAT {
        [Form::Arena, Form::Arena]
    } else if site == NESTED_FLAT_INLINE {
        [Form::Arena, Form::Packed]
    } else if site == NESTED_INLINE_FLAT {
        [Form::Packed, Form::Arena]
    } else if site == NESTED_INLINE_INLINE {
        [Form::Packed, Form::Packed]
    } else {
        [Form::Either, Form::Either]
    }
}

/// The storage-form class of a nested hop whose layout id is `layout`: `0` a flat run, `1` packed
/// inline values; `None` for another form, whose hop keeps `NESTED_SITE`'s `Form::Either`. Reads the
/// hint's form through `own_form_index` at this requicken.
pub(super) fn nested_hop_class(layout: u32) -> Option<usize> {
    match own_form_index(Some(layout)) {
        PLAIN_TAGGED_FORM_INDEX => Some(0),
        INLINE_FORM_INDEX => Some(1),
        _ => None,
    }
}

/// The site of a nested read whose hops are the classes `[first][second]` (`nested_hop_class`).
const NESTED_HOP_SITES: [[u8; NESTED_HOP_CLASSES]; NESTED_HOP_CLASSES] = [
    [NESTED_FLAT_FLAT, NESTED_FLAT_INLINE],
    [NESTED_INLINE_FLAT, NESTED_INLINE_INLINE],
];

/// The formed nested row of the classes `first` and `second` (`nested_hop_class`).
pub(super) fn nested_formed_handler(first: usize, second: usize) -> LaneRow {
    field_form(FIELD_LEAF_READ, NESTED_HOP_SITES[first][second])
}

pub(crate) const fn general_site(site: u8) -> bool {
    site == GENERAL_THIS || site == GENERAL_REGISTER
}

/// The generated general read of a `GetField` by its base: `GENERAL_THIS` for `this`,
/// `GENERAL_REGISTER` for a register, and `general_step_in_lane` for a nested or local base.
pub(super) fn general_handler(base: u16) -> LaneRow {
    if base == quench_runtime::bytecode::FieldBase::THIS.0 {
        field_form(FIELD_LEAF_READ, GENERAL_THIS)
    } else if quench_runtime::bytecode::FieldBase(base)
        .register_index()
        .is_some()
    {
        field_form(FIELD_LEAF_READ, GENERAL_REGISTER)
    } else {
        lane_row!(general_step_in_lane)
    }
}

/// The VM's general read of `atom` of `object` through cache `site`, as the row's host path
/// (`generated_row`'s `GENERAL_*` answer): a register's hint answers first (`primary_record_holder_field_hit`,
/// `proved_inherited_field_hit`), then the caches' probe (`field_step_in_lane`), with `record` the
/// instruction's address for a private name's site. `None` leaves to `general_step_in_lane`.
#[inline(always)]
pub(crate) fn general_field_read(
    cx: *mut LaneContext,
    record: usize,
    register: bool,
    object: Value,
    atom: u32,
    site: u16,
) -> Option<Value> {
    let vm = unsafe { vm(cx) };
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    let quick = if register && vm.specialized_operations_enabled(code) {
        vm.primary_record_holder_field_hit(code, object, site)
            .or_else(|| vm.proved_inherited_field_hit(code, object, site))
    } else {
        None
    };
    quick.or_else(|| field_step_in_lane(cx, record, code, object, atom, site))
}

/// Whether the nested site `i` reads two ordinary own entries, which `NESTED_SITE`'s row runs; a
/// `length` step (an array's or a string's own `length`) or a single step stays with
/// `get_field_nested_miss`.
pub(super) fn nested_row_site(vm: &Vm, code: &ResidualProgram, i: &LaneInstruction) -> bool {
    code.field_sites
        .get(i.imm() as usize)
        .is_some_and(|site| site.second.is_some_and(|(atom, _)| atom != vm.atom.length))
}

/// Whether site `site` is a field read of a Math call's callee (`MATH_CALL_SITE`, `MATH_CALL2_SITE`,
/// `MATH_CALL2_CONST_SITE`).
pub(crate) const fn math_site(site: u8) -> bool {
    site == MATH_CALL_SITE || site == MATH_CALL2_SITE || site == MATH_CALL2_CONST_SITE
}

/// The number of arguments the Math call of math site `site` passes.
pub(crate) const fn math_arity(site: u8) -> usize {
    if site == MATH_CALL_SITE {
        1
    } else {
        MATH_CALL2_ARITY
    }
}

/// Whether site `site` is a sinking read (`SINK_SITE`).
pub(crate) const fn sink_site(site: u8) -> bool {
    site == SINK_SITE
}

/// The cache of the store the sinking read `i` makes (`SINK_SITE`): its site's sink.
#[inline(always)]
pub(crate) fn sink_operands(cx: *mut LaneContext, i: &LaneInstruction) -> Option<u16> {
    // SAFETY: the context's program outlives the lane run.
    let code = unsafe { &*(*cx).code };
    code.field_sites
        .get(i.imm() as usize)?
        .sink
        .map(|(_, cache)| cache)
}

/// Whether site `site` reads through a VM entry lookup (`FieldPlan::Entry`, `FieldPlan::Hinted`).
pub(crate) const fn entry_site(site: u8) -> bool {
    site == POLYMORPHIC_SITE
        || site == HASHED_SITE
        || site == HOLDER_SITE
        || site == INHERITED_WALK_SITE
}

/// The entry lookup a non-polymorphic entry site makes (`EntryKind`); the polymorphic site's own
/// plan is `FieldPlan::Hinted`, whose entry is `EntryKind::Polymorphic` too.
pub(crate) const fn entry_kind(site: u8) -> quench_runtime::staged::property::EntryKind {
    use quench_runtime::staged::property::EntryKind;
    if site == POLYMORPHIC_SITE {
        EntryKind::Polymorphic
    } else if site == HASHED_SITE {
        EntryKind::Hashed
    } else if site == HOLDER_SITE {
        EntryKind::Holder
    } else {
        EntryKind::Inherited
    }
}

pub(crate) const fn private_field_site(site: u8) -> bool {
    site == PRIVATE_FIELD_THIS || site == PRIVATE_FIELD_REGISTER
}

pub(crate) const fn cached_field_site(site: u8) -> bool {
    site == CACHED_FIELD_THIS || site == CACHED_FIELD_REGISTER
}

pub(crate) const fn returning_site(this: bool, leaf: u8) -> u8 {
    own_site(this, RETURNING_FORM) + SITES_PER_FORM * leaf
}

pub(crate) const fn returning_field_site(site: u8) -> bool {
    site >= RETURNING_BASE
}

/// Saturating: a const branch for a site of another family still instantiates the call.
pub(crate) const fn returning_leaf(site: u8) -> u8 {
    site.saturating_sub(RETURNING_BASE) / SITES_PER_FORM
}

/// Whether `kind` is the kind of the returning own-field row of no leaf form, at `this` or a register
/// (`returning_site`): the leaf call's reads recognise it as the own read it is.
pub(super) fn returning_own_row(kind: RowKind) -> bool {
    kind == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(true, NOT_LEAF)).kind()
        || kind
            == lane_row!(generated_row; FIELD_LEAF_READ, ACC_NONE, returning_site(false, NOT_LEAF))
                .kind()
}

pub(crate) const fn cell_own_site(site: u8) -> bool {
    site == CELL_OWN_THIS
        || site == CELL_OWN_REGISTER
        || site == CELL_RUN_THIS
        || site == CELL_RUN_REGISTER
        || site == CELL_EXTRAS_THIS
        || site == CELL_EXTRAS_REGISTER
}

/// Whether site `site` reads through the record's inherited hint; of any receiver (`other`).
pub(crate) const fn inherited_site(site: u8) -> bool {
    site == INHERITED_THIS || site == INHERITED_REGISTER || inherited_other_site(site)
}

pub(crate) const fn inherited_other_site(site: u8) -> bool {
    site == INHERITED_OTHER_THIS || site == INHERITED_OTHER_REGISTER
}

/// Whether held site `site` reads any receiver's object part, not a direct object's alone.
pub(crate) const fn held_other_site(site: u8) -> bool {
    site == HELD_OTHER_THIS || site == HELD_OTHER_REGISTER || site == HELD_CELL_REGISTER
}
