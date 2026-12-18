//! The writability proofs of a dense backing: an element replaced in place where its owner is
//! alone, and a length change of an unshared, extensible backing.

use super::*;
use crate::heap::ELEMENT_RUN_OWNERS_OFFSET;
use super::super::{element_run, extras_run};
use crate::staged::{ArenaStage};

/// The header of the direct object `base`'s indexed store where a present element may be replaced
/// in place, as `Vm::try_replace_dense_element` requires of an object: the element run its extras
/// name, owned by it alone (`unshared_header`). The object's integrity, exotic and element facts
/// are not read here: a row that writes through this header is installed under the proof of
/// `Heap::holds_ordinary_elements`, which every edge that breaks those facts retires. Any other
/// value or object leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn object_writable_header<S: ArenaStage>(
    stage: &mut S,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (_, record) = crate::staged::object::direct_object_record(stage, base, miss)?;
    let extras = extras_of_record(stage, record, miss)?;
    let run = extras_run(stage, extras);
    let header = element_run(stage, run);
    unshared_header(stage, header, miss)
}

/// The header of the object record `record`'s indexed store where an element may be added in
/// place: its extras name an element run owned by it alone, the extras hold no fact beside the
/// shape (`ElementFacts`: no descriptor, sparse key, prototype role or observed values) and no rare
/// part (value keys, indexed descriptors, an arguments map), and the object is extensible. Its
/// prototype chain and hooks are the caller's (`clear_lookup`). Any other object leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn object_fillable_header<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let meta = crate::staged::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.meta_offset,
    );
    let barred = stage.and_imm(meta, u64::from(OBJECT.integrity_mask));
    let extensible = stage.eq_imm(barred, 0u32);
    stage.guard(extensible, miss)?;
    let extras = extras_of_record(stage, record, miss)?;
    let facts = stage.load_u8(
        Region::Payload.mutable(),
        extras,
        OBJECT.extras_element_facts_offset as i32,
    );
    let plain = stage.eq_imm(facts, 0u32);
    stage.guard(plain, miss)?;
    let rare = stage.load_u32(
        Region::Payload.mutable(),
        extras,
        OBJECT.extras_rare_offset as i32,
    );
    let common = stage.eq_imm(rare, 0u32);
    stage.guard(common, miss)?;
    let run = extras_run(stage, extras);
    let header = element_run(stage, run);
    unshared_header(stage, header, miss)
}

/// The header of the element run `header` proved owned by its array alone (`owners` is one).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unshared_header<S: Stage>(stage: &mut S, header: S::Word, miss: S::Miss) -> Option<S::Word> {
    let owners = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ELEMENT_RUN_OWNERS_OFFSET as i32,
    );
    let unique = stage.eq_imm(owners, 1u32);
    stage.guard(unique, miss)?;
    Some(header)
}

/// The extras record of the object at `record`, which holds its element run: the object has extras,
/// else it leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn extras_of_record<S: ArenaStage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<S::Word> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let extras = crate::staged::object::has_extras(stage, payload);
    stage.guard(extras, miss)?;
    Some(crate::staged::object::extras_record(stage, payload))
}

/// `backing` as a write through it needs it: its elements owned by this array alone, and the array
/// without extras (indexed descriptors, an arguments map, sparse elements or a prototype watch), so
/// its payload word is the backing's header (`array_header`). The array's integrity, frozen and
/// exotic bits are not read here: a row that writes through this backing rests on the
/// ordinary-elements proof (`Heap::holds_ordinary_elements`, `space::INTEGRITY`), which every edge
/// that breaks those bits retires. `None` leaves at `miss`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn writable_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    unshared_header(stage, backing.header, miss).map(|_| ())
}

/// `writable_backing` of an array that is also extensible, which a change of its length
/// (`push`, `pop`) needs: `Object::holds_ordinary_elements`' integrity bits are all clear.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn resizable_backing<S: ArenaStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<Backing<S::Word, Resizable>> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    unbarred_backing(stage, backing, ARRAY.integrity_mask, miss)?;
    Some(Backing {
        permission: std::marker::PhantomData,
        record: backing.record,
        header: backing.header,
        values: backing.values,
        length: backing.length,
    })
}

impl<W: Copy> Backing<W, Resizable> {
    /// The backing whose header is `header`, once its owner's proofs made it fillable
    /// (`write::fillable_backing`): owned alone, extensible, plain. Past those proofs nothing reads
    /// the record of a resizable backing, so the header stands in for it, as both families
    /// (an array record, an object's extras) name their run by it alike.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in super::super) fn fillable(header: W, values: W, length: W) -> Self {
        Backing { permission: std::marker::PhantomData, record: header, header, values, length }
    }
}

/// The private backing constructor already proved a plain payload. Ownership
/// and the requested integrity bits are the only remaining obligations.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn unbarred_backing<S: ArenaStage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    barred: u32,
    miss: S::Miss,
) -> Option<()> {
    unshared_header(stage, backing.header, miss)?;
    unbarred_record(stage, backing.record, barred, miss)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(in super::super) fn unbarred_record<S: ArenaStage>(
    stage: &mut S,
    record: S::Word,
    barred: u32,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let object = stage.add_imm(record, ARRAY.object_offset as u64);
    let meta = crate::staged::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        object,
        OBJECT.meta_offset,
    );
    let held = stage.and_imm(meta, u64::from(barred));
    let clear = stage.eq_imm(held, 0u32);
    stage.guard(clear, miss)
}
