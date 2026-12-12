//! The writability proofs of a dense backing: an element replaced in place where its owner is
//! alone, and a length change of an unshared, extensible backing.

use super::*;

/// The header of the direct object `base`'s indexed store where a present element may be replaced
/// in place, as `Vm::try_replace_dense_element` requires of an object: not exotic (a mapped
/// `arguments` mirrors its elements), not frozen, no index-keyed descriptor and no prototype's
/// dependents (`ElementFacts`, in the extras head), and the backing owned by it alone. Any other
/// value or object leaves at `miss`.
#[inline(always)]
pub(crate) fn object_writable_header<S: Stage>(
    stage: &mut S,
    object_records: S::Word,
    base: S::Word,
    miss: S::Miss,
) -> Option<S::Word> {
    let (_, record) =
        crate::staged::object::direct_object_record(stage, base, object_records, miss)?;
    ordinary_unfrozen_object(stage, record, miss)?;
    let extras = replaceable_extras(stage, record, miss)?;
    unshared_header(stage, extras, miss)
}

/// The ordinary and unfrozen proofs of `object_writable_header`: the object is not exotic and its
/// meta word holds no frozen bit.
#[inline(always)]
fn ordinary_unfrozen_object<S: Stage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let aux = crate::staged::object::aux_word(stage, record);
    let exotic = stage.and_imm(aux, u64::from(OBJECT.exotic_access_mask));
    let ordinary = stage.eq_imm(exotic, 0u32);
    stage.guard(ordinary, miss)?;
    let meta = crate::staged::object::header_u32(
        stage,
        Region::Records.mutable(),
        record,
        OBJECT.meta_offset,
    );
    let frozen = stage.and_imm(meta, u64::from(ARRAY.frozen_mask));
    let unfrozen = stage.eq_imm(frozen, 0u32);
    stage.guard(unfrozen, miss)
}

/// The extras of the object at `record`, proved to have extras and no element fact that blocks an
/// in-place replacement (`replace_blocking_facts`).
#[inline(always)]
fn replaceable_extras<S: Stage>(stage: &mut S, record: S::Word, miss: S::Miss) -> Option<S::Word> {
    use crate::heap::NATIVE_OBJECT_LAYOUT as OBJECT;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        record,
        OBJECT.payload_offset as i32,
    );
    let extras = crate::staged::object::has_extras(stage, payload);
    stage.guard(extras, miss)?;
    let extras = crate::staged::object::extras_pointer(stage, payload);
    let facts = stage.load_u8(
        Region::Payload.mutable(),
        extras,
        OBJECT.extras_element_facts_offset as i32,
    );
    let blocked = stage.and_imm(facts, u64::from(OBJECT.replace_blocking_facts));
    let free = stage.eq_imm(blocked, 0u32);
    stage.guard(free, miss)?;
    Some(extras)
}

/// The header of the indexed store held by `extras`, proved owned by its array alone.
#[inline(always)]
fn unshared_header<S: Stage>(stage: &mut S, extras: S::Word, miss: S::Miss) -> Option<S::Word> {
    use crate::heap::NATIVE_ARRAY_LAYOUT as ARRAY;
    let header = stage.load_u64(
        Region::Payload.mutable(),
        extras,
        (ARRAY.extras_elements_offset + ARRAY.elements_header_offset) as i32,
    );
    let owners = stage.load_u32(
        Region::Elements.mutable(),
        header,
        ARRAY.header_owners_offset as i32,
    );
    let unique = stage.eq_imm(owners, 1u32);
    stage.guard(unique, miss)?;
    Some(header)
}

/// `backing` as an in-place replacement needs it: its elements owned by this array alone, the
/// array not frozen and without extras (indexed descriptors, an arguments map, sparse
/// elements or a prototype watch), as `Vm::try_replace_record_element` requires. `None`
/// leaves at `miss`.
#[inline(always)]
pub fn writable_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    unbarred_backing(
        stage,
        backing,
        ARRAY.frozen_mask,
        OBJECT.replace_blocking_facts,
        miss,
    )
}

/// `writable_backing` of an array that is also extensible, which a change of its length
/// (`push`, `pop`) needs: `Object::holds_ordinary_elements`' integrity bits and `resize_blocking_facts`
/// are all clear.
#[inline(always)]
pub(crate) fn resizable_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    unbarred_backing(
        stage,
        backing,
        ARRAY.integrity_mask,
        OBJECT.resize_blocking_facts,
        miss,
    )
}

/// `backing` unshared, ordinary (plain or unblocked `extras`), and with none of the meta bits `barred`.
#[inline(always)]
fn unbarred_backing<S: Stage>(
    stage: &mut S,
    backing: Backing<S::Word>,
    barred: u32,
    blocking_facts: u8,
    miss: S::Miss,
) -> Option<()> {
    use crate::heap::{NATIVE_ARRAY_LAYOUT as ARRAY, NATIVE_OBJECT_LAYOUT as OBJECT};
    let owners = stage.load_u32(
        Region::Elements.mutable(),
        backing.header,
        ARRAY.header_owners_offset as i32,
    );
    let unique = stage.eq_imm(owners, 1u32);
    stage.guard(unique, miss)?;
    let object = stage.add_imm(backing.record, ARRAY.object_offset as u64);
    let meta = crate::staged::object::header_u32(
        stage,
        Region::ShapeWord.mutable(),
        object,
        OBJECT.meta_offset,
    );
    let held = stage.and_imm(meta, u64::from(barred));
    let clear = stage.eq_imm(held, 0u32);
    stage.guard(clear, miss)?;
    let payload = stage.load_u64(
        Region::Payload.mutable(),
        backing.record,
        (ARRAY.object_offset + OBJECT.payload_offset) as i32,
    );
    ordinary_array_payload(stage, object, payload, blocking_facts, miss)
}

#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn ordinary_array_payload<S: Stage>(
    stage: &mut S,
    object: S::Word,
    payload: S::Word,
    blocking_facts: u8,
    miss: S::Miss,
) -> Option<()> {
    let plain = crate::staged::object::plain_payload(stage, payload);
    stage
        .choose_leaving(
            plain,
            #[inline(always)]
            |_| Some(payload),
            #[inline(always)]
            |stage| {
                crate::staged::proof::extras_array_header(
                    stage,
                    object,
                    payload,
                    blocking_facts,
                    miss,
                )
            },
        )
        .map(|_| ())
}
