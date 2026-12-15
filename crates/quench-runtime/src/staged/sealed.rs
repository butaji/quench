//! Sealed records: the objects of a closed program's classes (AOT, `Division::Frozen`), whose layout
//! is a Static fact of the program, as are each field's place and the representation its fact names.
//! A field read is one load at its place and a write one store, with no shape test and no tag: the
//! layout facts are eliminated (rule 1), so the row is the place lookup alone (a transformation is a
//! table lookup). An element of a fixed array literal is a word at its index; a record whose class
//! must be told apart (a union of classes) holds its class in its first word, read and written as a
//! field. Every tier that keeps an object in this layout reads and writes it through the lenses of
//! `staged::optic` (`FieldLens`, `ElementLens`), which hold the one load and the one store of each.

use quench_edge::Held;
use crate::bytecode::Atom;
use super::machine::Staged;
use super::Stage;
use quench_facts::held::StoredValue;
use super::machine::{Lane, Machine, MachineScalar, Unary};
use super::region::Region;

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
    pub offset: i32,
    pub held: Held,
    pub property: Option<Atom>,
}

impl Place {
    /// The place of the word `index` past a record's start (its fields after any header words).
    pub fn word(index: usize, held: Held) -> Self {
        Place {
            offset: (index * FIELD_BYTES) as i32,
            held,
            property: None,
        }
    }
}

/// The address of the word at the int32 `index` (non-negative by its fact) of the words at `base`.
#[inline(always)]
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
#[inline(always)]
pub fn element_signed<S: Stage + MachineScalar>(
    stage: &mut S,
    base: <S as Machine>::Word,
    index: <S as Machine>::Word,
) -> <S as Machine>::Word {
    let wide = stage.raw_unary(Staged::WITNESS, Unary::SignExtend(Lane::I64), index);
    scaled_address(stage, base, wide)
}

/// `base` plus the int64 word index `wide` in words.
#[inline(always)]
fn scaled_address<S: Stage>(stage: &mut S, base: S::Word, wide: S::Word) -> S::Word {
    let offset = Stage::mul_imm(stage, wide, FIELD_BYTES as u64);
    Stage::add(stage, base, offset)
}
