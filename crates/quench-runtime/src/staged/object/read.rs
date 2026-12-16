//! Slot reads of an object layout: the value of a slot, its narrow decoding, and the interpreter's
//! read of an exact-shape object's own slot.

#[cfg(not(stencil_build))]
use super::super::{Arenas, Concrete};
use super::*;
use crate::typed_ir::Rep;
use crate::value::{NarrowLayout, narrow_upper_words};

#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
/// Value `slot` of an object of `layout`, which holds it, as the word its owner's `rep` encodes:
/// a `Value`'s bits for `Rep::Tagged` and `Rep::Int32`, the IEEE double for `Rep::Float64`
/// (`value_word` makes a `Value` of either). Only an arena slot holds a raw double: a packed or
/// narrow slot holds a narrow value whatever its owner's type, and reads as one, a `Value`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn read_slot<S: Stage>(
    stage: &mut S,
    layout: Layout<S::Word, S::Cond>,
    slot: u16,
    rep: Rep,
) -> S::Word {
    debug_assert!(usize::from(slot) < layout.storage_len);
    match layout.slots {
        Slots::Flat(base) => flat_read(stage, base, slot, rep),
        Slots::Packed(packed) => packed_read(stage, packed, slot, rep),
        Slots::Either {
            packed: Packed::Record(record),
            inline,
            flat,
        } => either_read(stage, record, inline, flat, slot, rep),
        Slots::Narrow(base) => narrow_read(stage, base, slot, rep),
    }
}

/// `read_slot` of an object whose slots are packed in `record`'s payload, or flat at `flat`, as `inline`
/// says. One operand serves both forms (`site_offset`): a stencil numbers its holes as the row runs.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn either_read<S: Stage>(
    stage: &mut S,
    record: S::Word,
    inline: S::Cond,
    flat: S::Word,
    slot: u16,
    rep: Rep,
) -> S::Word {
    let offset = site_offset(stage, slot);
    stage.choose(
        inline,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let half = stage.shr_imm(offset, HALF_SHIFT);
            let address = stage.add(record, half);
            let narrow = stage.load_u32(
                Region::Payload.mutable(),
                address,
                OBJECT.payload_offset as i32,
            );
            decode_narrow(stage, narrow)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let address = stage.add(flat, offset);
            match rep {
                Rep::Float64 => {
                    stage.load_f64(Region::ObjectSlots.mutable(), address, 0)
                }
                Rep::Int32 | Rep::Int64 | Rep::Tagged => {
                    stage.load_u64(Region::ObjectSlots.mutable(), address, 0)
                }
            }
        },
    )
}

/// The `Value` bits of the word `read_slot` read at `slot` of `layout` in `rep`: a raw double
/// of an arena run boxed (`Stage::box_number`), any other word as it is.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn read_slot_value<S: Stage>(
    stage: &mut S,
    layout: Layout<S::Word, S::Cond>,
    slot: u16,
    rep: Rep,
) -> S::Word {
    match (rep, layout.slots) {
        (Rep::Float64, Slots::Flat(_)) => {
            let number = read_slot(stage, layout, slot, rep);
            stage.box_number(super::super::Float64::of_row(number))
        }
        (
            Rep::Float64,
            Slots::Either {
                packed,
                inline,
                flat,
            },
        ) => stage.choose(
            inline,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| packed_read(stage, packed, slot, Rep::Tagged),
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| {
                let number = flat_read(stage, flat, slot, rep);
                stage.box_number(super::super::Float64::of_row(number))
            },
        ),
        _ => read_slot(stage, layout, slot, Rep::Tagged),
    }
}

/// `read_slot` at a run-time `index` (a for-in key's listed slot): value `index` of an object
/// of `layout`, which the caller proved holds it (`index < layout.storage_len`), as the word
/// its owner's `rep` encodes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn read_slot_at<S: Stage>(
    stage: &mut S,
    layout: Layout<S::Word, S::Cond>,
    index: S::Word,
    rep: Rep,
) -> S::Word {
    match layout.slots {
        Slots::Flat(base) => flat_read_at(stage, base, index, rep),
        Slots::Packed(packed) => packed_read_at(stage, packed, index, rep),
        Slots::Either {
            packed,
            inline,
            flat,
        } => stage.choose(
            inline,
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| packed_read_at(stage, packed, index, rep),
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            |stage| flat_read_at(stage, flat, index, rep),
        ),
        Slots::Narrow(base) => {
            debug_assert!(
                rep != Rep::Float64,
                "a narrow run holds narrow values, never a raw double"
            );
            let offset = stage.mul_imm(index, u64::from(u32::BITS / OBJECT_BYTE_BITS));
            let address = stage.add(base, offset);
            let narrow = stage.load_u32(Region::ObjectSlots.mutable(), address, 0);
            decode_narrow(stage, narrow)
        }
    }
}

/// Flat value `index` of the run at `base`, `index` a run-time word.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn flat_read_at<S: Stage>(
    stage: &mut S,
    base: S::Word,
    index: S::Word,
    rep: Rep,
) -> S::Word {
    let offset = stage.mul_imm(index, OBJECT.property_value_size as u64);
    let address = stage.add(base, offset);
    match rep {
        Rep::Float64 => stage.load_f64(Region::ObjectSlots.mutable(), address, 0),
        Rep::Int32 | Rep::Int64 | Rep::Tagged => {
            stage.load_u64(Region::ObjectSlots.mutable(), address, 0)
        }
    }
}

/// Packed value `index` (0 or 1, a run-time word): its half of the payload word, loaded alone, decoded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn packed_read_at<S: Stage>(
    stage: &mut S,
    packed: Packed<S::Word>,
    index: S::Word,
    rep: Rep,
) -> S::Word {
    const _: () = assert!(
        OBJECT.inline_property_count == 2,
        "a packed index selects one of two halves"
    );
    debug_assert!(
        rep != Rep::Float64,
        "a packed slot holds a narrow value, never a raw double"
    );
    let Packed::Record(record) = packed;
    let offset = stage.mul_imm(index, HALF_BYTES);
    let address = stage.add(record, offset);
    let narrow = stage.load_u32(
        Region::Payload.mutable(),
        address,
        OBJECT.payload_offset as i32,
    );
    decode_narrow(stage, narrow)
}

/// Narrow value `slot` of the run whose word zero is at `base`, decoded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn narrow_read<S: Stage>(stage: &mut S, base: S::Word, slot: u16, _rep: Rep) -> S::Word {
    const _: () = assert!(
        cfg!(target_endian = "little"),
        "narrow slot i is the u32 at byte 4 * i"
    );
    let offset = stage.site(u64::from(slot) * u64::from(u32::BITS / OBJECT_BYTE_BITS));
    let address = stage.add_imm(base, offset);
    let narrow = stage.load_u32(Region::ObjectSlots.mutable(), address, 0);
    decode_narrow(stage, narrow)
}

/// The shift from a slot's byte offset in a flat run to its half's in the packed payload word.
const HALF_SHIFT: u64 = (OBJECT.property_value_size as u64 / HALF_BYTES).trailing_zeros() as u64;

/// The byte offset of `slot` in a flat run, a per-site operand, as a word: the one operand a read of
/// either form takes, the packed half's offset being it shifted (`HALF_SHIFT`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn site_offset<S: Stage>(stage: &mut S, slot: u16) -> S::Word {
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    let zero = stage.constant(0);
    stage.add_imm(zero, offset)
}

/// Flat value `slot`: the slot is a per-site operand, so its byte offset is a hole.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn flat_read<S: Stage>(stage: &mut S, base: S::Word, slot: u16, rep: Rep) -> S::Word {
    let offset = stage.site(u64::from(slot) * OBJECT.property_value_size as u64);
    match rep {
        Rep::Float64 => {
            let address = stage.add_imm(base, offset);
            stage.load_f64(Region::ObjectSlots.mutable(), address, 0)
        }
        Rep::Int32 | Rep::Int64 | Rep::Tagged => {
            stage.load_site(Region::ObjectSlots.mutable(), base, offset)
        }
    }
}

/// Packed value `slot`: its half of the payload word, decoded.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn packed_read<S: Stage>(
    stage: &mut S,
    packed: Packed<S::Word>,
    slot: u16,
    _rep: Rep,
) -> S::Word {
    debug_assert!(usize::from(slot) < OBJECT.inline_property_count);
    let Packed::Record(record) = packed;
    // The slot's own half, not the payload word shifted: a store to the other half (`p.val = …`
    // before `p = p.link`) then forwards to no load of it, where a word load overlapping that
    // recent narrow store waits for it to retire.
    let shift = stage.site(u64::from(slot) * u64::from(u32::BITS));
    let zero = stage.constant(0);
    let bits = stage.add_imm(zero, shift);
    let offset = stage.shr_imm(bits, u64::from(u8::BITS.trailing_zeros()));
    let address = stage.add(record, offset);
    let narrow = stage.load_u32(
        Region::Payload.mutable(),
        address,
        OBJECT.payload_offset as i32,
    );
    decode_narrow(stage, narrow)
}

/// The value a narrow word (`Value::to_narrow`), zero-extended, encodes (`Value::from_narrow`):
/// an integer's code shifted down under the int tag, or a reference's upper word by its code
/// beside its index.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn decode_narrow<S: Stage>(stage: &mut S, narrow: S::Word) -> S::Word {
    let upper_words = stage.constant(narrow_upper_words() as u64);
    decode_narrow_through(stage, narrow, upper_words)
}

/// `decode_narrow` with the reference codes' upper words at `upper_words`, a copy of
/// `NarrowLayout::upper_words` (an ahead-of-time image links its own).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn decode_narrow_through<S: Stage>(
    stage: &mut S,
    narrow: S::Word,
    upper_words: S::Word,
) -> S::Word {
    let flag = stage.and_imm(narrow, u64::from(NarrowLayout::INTEGER_FLAG));
    let integer = stage.ne_imm(flag, 0u32);
    stage.choose(
        integer,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let shifted = stage.sar32_imm(narrow, NarrowLayout::CODE_SHIFT);
            super::super::value::int_word(stage, shifted)
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let code = stage.shr_imm(narrow, NarrowLayout::CODE_SHIFT);
            let code = stage.and_imm(code, u64::from(NarrowLayout::CODE_MASK));
            let offset = stage.mul_imm(code, std::mem::size_of::<u64>() as u64);
            let entry = stage.add(upper_words, offset);
            let upper = stage.load_table(Region::HeapMeta.readonly(), entry);
            let lower = stage.shr_imm(narrow, NarrowLayout::INDEX_SHIFT);
            stage.or(upper, lower)
        },
    )
}

#[cfg(not(stencil_build))]
/// The value at `slot` of the live object `object`, whose exact shape (no dictionary) holds
/// it, through the property tables of `arenas`: the interpreter's reading of `own_layout` and
/// `read_slot`.
///
/// # Safety
/// `object` is a live record whose exact shape covers `slot`, and `arenas` are the bases of the
/// live heap the object belongs to.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub unsafe fn concrete_own_read(
    object: &crate::heap::Object,
    mut stage: Concrete<Arenas>,
    slot: usize,
) -> crate::Value {
    let record = object as *const crate::heap::Object as u64;
    let word = header_u32(
        &mut stage,
        Region::ShapeWord.mutable(),
        record,
        OBJECT.auxiliary_offset,
    );
    let layout = formed_own_layout(
        &mut stage,
        record,
        word,
        Form::Either,
        slot + 1,
        PackedAccess::Reload,
        (),
    )
    .expect("the interpreter knows every storage form");
    crate::Value::from_bits(read_slot(
        &mut stage,
        layout,
        slot as u16,
        Rep::Tagged,
    ))
}
