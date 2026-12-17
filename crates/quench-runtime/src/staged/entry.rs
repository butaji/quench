//! A data field's read through the IC site's entry record (form b), own or held by the
//! receiver's prototype: the record's shape, the holder and the slot are read at run time from
//! the entry the site table keeps, not held as per-site operands. A specializer's only hole is
//! the entry's address, so the code never changes when the site's feedback does (the entry
//! record is the one feedback authority).

use super::{ArenaStage, Shaped, Stage};
use super::object::{
    arena_run, decode_narrow, extras_record, has_extras, inline_storage, plain_payload,
};
use super::region::Region;
use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
use crate::vm::NATIVE_FIELD_CACHE_LAYOUT as ENTRY;

#[path = "entry/bound.rs"]
mod bound;
use bound::BoundSites;

#[path = "entry/store.rs"]
mod store;
#[cfg(stencil_build)]
pub(crate) use store::entry_backing;
pub(crate) use store::site_store;

// The entry's words are complemented by an all-ones word (a difference from it) for the shapes
// and by zero for the slot: the guards below read them without a xor.
const _: () = assert!(ENTRY.receiver_complement == u32::MAX && ENTRY.slot_complement == 0);

/// Guards that the shape of the object record at `record` is the one the entry at `entry`
/// stores in its word at `offset`, complemented by `complement`: the stored word and the
/// record's shape complemented differ by zero. A read (`READ`) compares the shape the entry
/// recorded (`object::entry_shape`); a store compares it with the constant mark
/// (`object::exact_shape`), so it misses an object whose values code holds as constants.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn shape_matches<S: ArenaStage, const READ: bool>(
    stage: &mut S,
    record: S::Word,
    entry: S::Word,
    (offset, complement): (usize, u32),
    miss: S::Miss,
) -> Option<Shaped<S::Word>> {
    let exact = if READ {
        super::object::entry_shape(stage, record)
    } else {
        super::object::exact_shape(stage, record)
    };
    let stored = stage.load_u32(Region::HeapMeta.mutable(), entry, offset as i32);
    let complement = stage.constant(u64::from(complement));
    let wanted = stage.sub(complement, exact);
    let difference = stage.sub(stored, wanted);
    let same = stage.eq_imm(difference, 0u32);
    stage.guard(same, miss)?;
    Some(Shaped::of_guard(record))
}

/// The value at `slot` of the object record at `record`, whose shape the caller proved: `None`
/// (leaving at `miss`) where its values are not plain (extras displaced them). Packed values
/// decode from the record, flat ones read from the arena run.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn plain_value<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    slot: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let plain = plain_payload(stage, payload);
    stage.guard(plain, miss)?;
    plain_slot(stage, record, payload, slot, miss)
}

/// The value at `slot` of the record at `record` whose payload word `payload` holds plain
/// storage (`plain_payload`): packed values decode from the record, flat ones read from the arena
/// run; `None` (leaving at `miss`) for a narrow run (`object::flat_run`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plain_slot<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    payload: S::Word,
    slot: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let inline = inline_storage(stage, record);
    stage.choose_leaving(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let half = stage.mul_imm(slot, std::mem::size_of::<u32>() as u64);
            let address = stage.add(record, half);
            let narrow = stage.load_u32(
                Region::Payload.mutable(),
                address,
                OBJECT.payload_offset as i32,
            );
            Some(decode_narrow(stage, narrow))
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let run = super::object::flat_run(stage, payload, miss)?;
            let offset = stage.mul_imm(slot, OBJECT.property_value_size as u64);
            let address = stage.add(run, offset);
            Some(stage.load_u64(Region::ObjectSlots.mutable(), address, 0))
        },
    )
}

/// A field read through two cache entries: the first names a value the second entry's site reads from.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(any(stencil_build, test))]
pub(crate) fn site_chain<S: ArenaStage>(
    stage: &mut S,
    tables: (S::Word, S::Word),
    object: S::Word,
    (first, second): (S::Imm, S::Imm),
    miss: S::Miss,
) -> Option<S::Word> {
    BoundSites::bind(stage, tables, miss)?.lookup(object, [first, second])
}

/// The value at `slot` of the prototype record `holder`, whose shape the caller proved: a
/// prototype keeps its values in its extras (`Object::mark_as_prototype`), wide and inline or as
/// a run in the arena, so `None` (leaving at `miss`) where it has none, or where an inline value
/// is past the inline ones.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn holder_value<S: ArenaStage>(
    stage: &mut S,
    holder: S::Word,
    slot: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        holder,
        OBJECT.payload_offset as i32,
    );
    let extras = has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let pointer = extras_record(stage, payload);
    let inline = inline_storage(stage, holder);
    let limit = stage.constant(OBJECT.inline_property_count as u64);
    let below = stage.ult(slot, limit);
    let flat = stage.not(inline);
    let fits = stage.any(flat, below);
    stage.guard(fits, miss)?;
    let run = holder_run(stage, inline, pointer);
    let offset = stage.mul_imm(slot, OBJECT.property_value_size as u64);
    let address = stage.add(run, offset);
    Some(stage.load_u64(Region::ObjectSlots.mutable(), address, 0))
}

/// The run of a prototype's values in its extras at `pointer`: the inline values there where
/// `inline` holds, else the arena run the extras start.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn holder_run<S: ArenaStage>(stage: &mut S, inline: S::Cond, pointer: S::Word) -> S::Word {
    stage.choose(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.add_imm(pointer, OBJECT.extras_inline_values_offset as u64),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let start = stage.load_u32(
                Region::Payload.mutable(),
                pointer,
                OBJECT.extras_arena_start_offset as i32,
            );
            arena_run(stage, start)
        },
    )
}

/// The id and object record that `object` names, `None` (leaving at `miss`) where the word is no
/// direct object.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn direct_record<S: ArenaStage>(
    stage: &mut S,
    object: S::Word,
    miss: S::Miss,
) -> Option<(S::Word, S::Word)> {
    let id = super::object::ObjectRecords::direct_id(stage, object, miss)?;
    Some((id.index(), id.resolve(stage)))
}

/// The folded value of a prototype-held read (`PrototypeProof::Linked`): the receiver `record` has
/// exact shape `shape` and prototype link `link`, so its holder is the one the read was folded
/// against and `value` is the folded constant (a Stable fact a code's live check holds). `None`
/// (leaving at `miss`) for any other receiver. Shape and link are the caller's values, compared here.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn held_constant<S: Stage>(
    stage: &mut S,
    _receiver: super::Linked<S::Word>,
    value: u64,
) -> S::Word {
    stage.constant(value)
}

/// The receiver check of a prototype-held read (`held_constant`, `guard::prototype`): the record `record` has
/// exact shape `shape` and prototype link `link`, else the caller leaves at `miss`. The one definition of the pair.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn shape_link_matches<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    (shape, link): (u64, u64),
    miss: S::Miss,
) -> Option<super::Linked<S::Word>> {
    let exact = super::object::exact_shape(stage, record);
    let same = stage.eq_imm(exact, shape);
    stage.guard(same, miss)?;
    let prototype = super::object::proto_link(stage, record);
    let same = stage.eq_imm(prototype, link);
    stage.guard(same, miss)?;
    Some(super::Linked::of_guard(record))
}

/// `site_read` of an own entry alone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn site_own_read<S: ArenaStage>(
    stage: &mut S,
    entries: S::Word,
    object: S::Word,
    offset: S::Imm,
    miss: S::Miss,
) -> Option<S::Word> {
    BoundSites::bind_own(stage, entries, miss)?.own_read(object, [offset])
}

/// `site_chain` of own entries alone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn site_own_chain<S: ArenaStage>(
    stage: &mut S,
    entries: S::Word,
    object: S::Word,
    (first, second): (S::Imm, S::Imm),
    miss: S::Miss,
) -> Option<S::Word> {
    BoundSites::bind_own(stage, entries, miss)?.own_read(object, [first, second])
}

/// A field read through the cache entry `offset` bytes into the field cache table `entries`
/// of the object `object` names, in the record table or, where the function record table
/// `functions` is present, a function's: the data value the entry holds (`BoundSites::lookup`),
/// or `None` (leaving at `miss`) where either table is absent too. The offset is the row's only
/// per-site operand, so a site is read as the interpreter's cached read reads it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn site_read<S: ArenaStage>(
    stage: &mut S,
    tables: (S::Word, S::Word),
    object: S::Word,
    offset: S::Imm,
    miss: S::Miss,
) -> Option<S::Word> {
    BoundSites::bind(stage, tables, miss)?.lookup(object, [offset])
}

/// A nested lookup's chain of two reads, `object.first.second` (`FieldLookup::Site`): the value
/// the first entry reads is the object the second reads from, and the tables are proved once.
#[cfg_attr(not(quench_unoptimized), inline(always))]
#[cfg(stencil_build)]
pub(crate) fn entry_word<S: Stage>(stage: &mut S, entry: S::Word, offset: S::Imm) -> S::Word {
    stage.load_site(Region::LoopEntry.readonly(), entry, offset)
}

/// The interpreter's `site_read` of `object` through the stored field cache entry `entry` (at
/// byte 0 of its table), over the heap's own tables.
#[cfg(test)]
fn concrete_read_entry(
    heap: &crate::heap::Heap,
    object: crate::Value,
    entry: &[u32; 4],
) -> Option<crate::Value> {
    // SAFETY: a stored entry, and the heap's live record table and arena.
    unsafe { super::ic::concrete_site_read(heap, entry.as_ptr() as u64, object, 0) }
}

#[cfg(test)]
mod tests;
