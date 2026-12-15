//! The optics of state: a `Lens` reads and writes one part of a whole word. Every access kind a lowering makes to state is one
//! instance: a field or addressed array element (`PlaceLens`), an environment cell reached through its parent
//! links (`CellLens`), and a register-kept field (`VariableLens`, in the compiled backend, whose machine holds the variable).
//! Each instance keeps one implementation of its access, here, so a lowering reaches memory through a lens alone.
//!
//! The laws every instance keeps, for a whole `w`, parts `a` and `b`, and `put` taking the proof its value carries:
//! - get-put: `put(w, get(w)) == w`, and the state is unchanged;
//! - put-get: `get(put(w, a)) == a`;
//! - put-put: `put(put(w, a), b)` leaves the same state as `put(w, b)`.
//!
//! `put` returns the whole, so a lens's whole is a word it does not change: a record's address or an element's. The laws
//! are checked on the interpreter's stage (`Concrete`) in `quench-analysis-test/tests/optic_laws.rs`.

use super::Stage;
use quench_facts::held::StoredValue;
use super::region::Region;
use super::sealed::{Held, Place};

/// A part of a whole word, read and written on the stage `S` (the interface every access kind lowers through).
pub trait Lens<S: Stage> {
    /// The word the part is held in: a record's address, or an element's address.
    type Whole: Copy;
    /// The word of the part.
    type Part: Copy;
    /// The part of `whole`.
    fn get(&self, stage: &mut S, whole: Self::Whole) -> Self::Part;
    /// `whole` with `part` written into it, under the proof its value carries (`StoredValue::with`). Returns `whole`.
    fn put(&self, stage: &mut S, whole: Self::Whole, part: StoredValue<Self::Part>) -> Self::Whole;
}

/// An already addressed place. The type fixes its alias region. Only a
/// field can use its record's region, since an index may select any slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceLens<const ELEMENT: bool>(Place);

impl Place {
    pub const fn field_lens(self) -> PlaceLens<false> {
        PlaceLens(self)
    }

    pub const fn element_lens(self) -> PlaceLens<true> {
        PlaceLens(self)
    }
}

impl<const ELEMENT: bool> PlaceLens<ELEMENT> {
    const REGION: Region = if ELEMENT { Region::ObjectSlots } else { Region::Fields };
}

impl<S: Stage, const ELEMENT: bool> Lens<S> for PlaceLens<ELEMENT> {
    type Whole = S::Word;
    type Part = S::Word;

    #[inline(always)]
    fn get(&self, stage: &mut S, whole: S::Word) -> S::Word {
        load(stage, Self::REGION, whole, self.0)
    }

    #[inline(always)]
    fn put(&self, stage: &mut S, whole: S::Word, part: StoredValue<S::Word>) -> S::Word {
        store(stage, Self::REGION, whole, self.0, part.word());
        whole
    }
}

/// An environment cell: the record `links` parent links out from the whole (each link the record's word 0) holds it at
/// `place`. The whole is the record the cell's chain starts at, and a write leaves the chain unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellLens {
    pub links: u16,
    pub place: Place,
}

impl CellLens {
    /// The record the cell lives in: `links` parent links out from `whole`.
    fn record<S: Stage>(&self, stage: &mut S, whole: S::Word) -> S::Word {
        let parent = Place::word(0, Held::Word).field_lens();
        let mut record = whole;
        for _ in 0..self.links {
            record = parent.get(stage, record);
        }
        record
    }
}

impl<S: Stage> Lens<S> for CellLens {
    type Whole = S::Word;
    type Part = S::Word;

    #[inline(always)]
    fn get(&self, stage: &mut S, whole: S::Word) -> S::Word {
        let record = self.record(stage, whole);
        self.place.field_lens().get(stage, record)
    }

    #[inline(always)]
    fn put(&self, stage: &mut S, whole: S::Word, part: StoredValue<S::Word>) -> S::Word {
        let record = self.record(stage, whole);
        self.place.field_lens().put(stage, record, part);
        whole
    }
}

/// The one load of a lens's part: `place`'s word (or its narrower one) at `base` in `region`.
#[inline(always)]
fn load<S: Stage>(stage: &mut S, region: Region, base: S::Word, place: Place) -> S::Word {
    let at = region.mutable().holding(place.property);
    match place.held {
        Held::Int32 => stage.load_i32(at, base, place.offset),
        Held::Float64 => stage.load_f64(at, base, place.offset),
        Held::Word | Held::Optional => stage.load_u64(at, base, place.offset),
        Held::Byte => stage.load_u8(at, base, place.offset),
    }
}

/// The one store of a lens's part: `value` written at `place` of `base` in `region`.
#[inline(always)]
fn store<S: Stage>(stage: &mut S, region: Region, base: S::Word, place: Place, value: S::Word) {
    let at = region.mutable().holding(place.property);
    match place.held {
        Held::Int32 => stage.store_u32(at, base, place.offset, value),
        Held::Float64 => stage.store_f64(at, base, place.offset, value),
        Held::Word | Held::Optional => stage.store_u64(at, base, place.offset, value),
        Held::Byte => stage.store_u8(at, base, place.offset, value),
    }
}
