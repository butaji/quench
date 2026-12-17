//! Sealed records: the objects of a closed program's classes (AOT, `Division::Frozen`), whose layout
//! is a Static fact of the program, as are each field's place and the representation its fact names.
//! A field read is one load at its place and a write one store, with no shape test and no tag: the
//! layout facts are eliminated (rule 1), so the row is the place lookup alone (a transformation is a
//! table lookup). An element of a fixed array literal is a word at its index; a record whose class
//! must be told apart (a union of classes) holds its class in its first word, read and written as a
//! field. Every tier that keeps an object in this layout reads and writes it through the lenses of
//! `staged::optic` (`PlaceLens`), which hold the one load and the one store of each.

use crate::staged::machine::Staged;
use crate::bytecode::Atom;
use super::Stage;
use super::layout_offsets::Origin;
use super::region::Region;
use super::machine::{Lane, Machine, MachineScalar, Unary};

/// The bytes of one field word: every field takes a word, whatever it holds.
pub const FIELD_BYTES: usize = 8;

/// The representation a field holds by its fact: an int32, a binary64, or a word (an address, or 0
/// for `null`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Held {
    Int32,
    Float64,
    Word,
    /// A sign-extended int32 or the shared absent integer sentinel.
    Optional,
    /// A boolean: one byte, 0 or 1.
    Byte,
}

/// A field's place: its byte offset in the record, the representation it holds, and the property atom
/// it holds where it is an object's named field (its alias region, `Access::property`); a record's own
/// words (a class word, a length, a slot) name none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    origin: Origin,
    pub offset: i32,
    pub held: Held,
    pub property: Option<Atom>,
}

impl Place {
    pub(super) fn elements(words: usize, held: Held, origin: Origin) -> Self {
        let mut place = Self::word(words, held);
        place.origin = origin;
        place.offset -= (origin.base() * FIELD_BYTES) as i32;
        place
    }

    /// Literal definitions carry a physical ordinal, independent of the
    /// guest origin. Compose it with the same place used for indexed access.
    pub fn definition_lens(self, ordinal: u32) -> Option<super::optic::PlaceLens<true>> {
        let key = self.origin.base().checked_add(ordinal as usize)?;
        let bytes = i32::try_from(key.checked_mul(FIELD_BYTES)?).ok()?;
        let offset = self.offset.checked_add(bytes)?;
        Some(Self { offset, ..self }.element_lens())
    }

    /// The place of the word `index` past a record's start (its fields after any header words).
    pub fn word(index: usize, held: Held) -> Self {
        Place {
            origin: Origin::Zero,
            offset: (index * FIELD_BYTES) as i32,
            held,
            property: None,
        }
    }
}

/// The field at `place` of `record`: a field word's region is its property, else its offset (`Region::Fields`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn read<S: Stage>(stage: &mut S, record: S::Word, place: Place) -> S::Word {
    load(stage, Region::Fields, record, place)
}

/// Writes `value` to the field at `place` of `record`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn write<S: Stage>(stage: &mut S, record: S::Word, place: Place, value: S::Word) {
    store(stage, Region::Fields, record, place, value)
}

/// The element at `place` past `address` (an array's word, by a computed index or by its constant
/// one): every element word is in one region, apart from field words, since an index can reach any.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn read_element<S: Stage>(stage: &mut S, address: S::Word, place: Place) -> S::Word {
    load(stage, Region::ObjectSlots, address, place)
}

/// Writes `value` to the element at `place` past `address` (`read_element`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn write_element<S: Stage>(stage: &mut S, address: S::Word, place: Place, value: S::Word) {
    store(stage, Region::ObjectSlots, address, place, value)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn load<S: Stage>(stage: &mut S, region: Region, base: S::Word, place: Place) -> S::Word {
    let at = region.mutable().holding(place.property);
    match place.held {
        Held::Int32 => stage.load_i32(at, base, place.offset),
        Held::Float64 => stage.load_f64(at, base, place.offset),
        Held::Word | Held::Optional => stage.load_u64(at, base, place.offset),
        Held::Byte => stage.load_u8(at, base, place.offset),
    }
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn store<S: Stage>(stage: &mut S, region: Region, base: S::Word, place: Place, value: S::Word) {
    let at = region.mutable().holding(place.property);
    match place.held {
        Held::Int32 => stage.store_u32(at, base, place.offset, value),
        Held::Float64 => stage.store_f64(at, base, place.offset, value),
        Held::Word | Held::Optional => stage.store_u64(at, base, place.offset, value),
        Held::Byte => stage.store_u8(at, base, place.offset, value),
    }
}

/// The address of the word at the int32 `index` (non-negative by its fact) of the words at `base`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn element<S: Stage + MachineScalar>(
    stage: &mut S,
    base: <S as Machine>::Word,
    index: <S as Machine>::Word,
) -> <S as Machine>::Word {
    let wide = stage.raw_unary(Staged::WITNESS, Unary::ZeroExtend(Lane::I64), index);
    scaled_address(stage, base, wide)
}

/// The address of the word at the int32 `index` of any sign, of the words at `base`: the int32 sign-extended, so a
/// negative index steps back from `base`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn element_signed<S: Stage + MachineScalar>(
    stage: &mut S,
    base: <S as Machine>::Word,
    index: <S as Machine>::Word,
) -> <S as Machine>::Word {
    let wide = stage.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), index);
    scaled_address(stage, base, wide)
}

/// `base` plus the int64 word index `wide` in words.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn scaled_address<S: Stage>(stage: &mut S, base: S::Word, wide: S::Word) -> S::Word {
    let offset = Stage::mul_imm(stage, wide, FIELD_BYTES as u64);
    Stage::add(stage, base, offset)
}
