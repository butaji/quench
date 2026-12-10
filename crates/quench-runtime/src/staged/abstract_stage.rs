//! The abstract stage: every staged row run on what a build knows of its words (`AbstractWord`)
//! and of the records they name (`Points`), so the facts a specializer folds are the rows' own
//! outcomes, derived from the one semantics (Van Horn and Might, "Abstracting Abstract Machines",
//! ICFP 2010). It is the static half of the Emit projection: what Emit's code may assume.
//!
//! A condition the stage cannot decide runs both arms and joins their words; a guard it knows
//! fails leaves the row (the instruction exits there on every run). Loads read the abstract store,
//! one value per (allocation site, alias region, field) joined over every store to it, which is
//! what makes a row's own shape test decide where every record of a site has one shape.

use super::abstract_word::{AbstractCond, AbstractWord};
use super::region::{Access, Region};
use super::{Stage, Table};
use std::collections::HashMap;

#[path = "abstract_stage/numeric.rs"]
mod numeric;
#[path = "abstract_stage/points.rs"]
mod points;
pub use points::{AbstractValue, Points, Site, SiteSet};

/// The key of one abstract store cell: a site's word in an alias region, at a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Cell {
    site: Site,
    region: Region,
    field: Field,
}

/// Which word of a record a cell is: the property a sealed field word holds, else its byte offset
/// from the record's address, or any word of the region where the offset is not known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Field {
    Property(u32),
    Offset(i64),
    Any,
}

/// The abstract stage: the site sets it interned, the abstract store, and how many undecided arms
/// it is inside (a frame write there is a weak update: the arm may not run).
#[derive(Default)]
pub struct Abstract {
    sets: points::Interner,
    store: HashMap<Cell, AbstractValue>,
    undecided: u32,
    /// Whether a store grew a cell since the driver last asked (`Abstract::grew`): the store is
    /// shared by every function, so a growth re-runs the readers.
    grew: bool,
    /// Whether a row the stage does not run (an unresolved step that writes the heap) may have
    /// written any cell: every load then reads any word of its width.
    escaped: bool,
    /// Each allocation site's position (function, pc) and what it makes, by site.
    sites: Vec<((u32, u32), super::Allocation)>,
    site_index: HashMap<(u32, u32), Site>,
    /// How many times each cell grew: past `WIDENING_ROUNDS` a growing cell holds any word.
    rounds: HashMap<Cell, u8>,
}

crate::projection!(Abstract => Emit);

impl Abstract {
    /// Whether the running row is inside an arm whose condition the stage did not decide.
    pub fn undecided(&self) -> bool {
        self.undecided > 0
    }

    /// Whether the store grew since the last call, which resets the answer.
    pub fn grew(&mut self) -> bool {
        std::mem::take(&mut self.grew)
    }

    /// Records that a step the stage did not run may have written any cell.
    pub fn escape(&mut self) {
        self.grew |= !self.escaped;
        self.escaped = true;
    }

    /// The record the allocation at `at` (function, pc) makes: its site's, one per position.
    #[cold]
    pub fn allocate(&mut self, at: (u32, u32), allocation: super::Allocation) -> AbstractValue {
        let next = self.sites.len() as Site;
        let site = *self.site_index.entry(at).or_insert(next);
        if site == next {
            self.sites.push((at, allocation));
        }
        self.record_of(site, AbstractWord::TOP)
    }

    /// What the allocation of `site` makes.
    pub fn allocation(&self, site: Site) -> super::Allocation {
        self.sites[site as usize].1
    }

    /// The word naming a fresh record of `site`.
    pub fn record_of(&mut self, site: Site, word: AbstractWord) -> AbstractValue {
        AbstractValue {
            word,
            points: Points::record(self.sets.one(site), 0),
        }
    }

    /// The sites `value` may name.
    pub fn sites(&self, value: AbstractValue) -> &[Site] {
        self.sets.members(value.points.set())
    }

    /// The cells a store or load names: the analysis's, run once per compilation (`#[cold]` off the
    /// per-operation path).
    #[cold]
    fn cells(&self, at: Access, base: AbstractValue, offset: i32) -> Vec<Cell> {
        let field = match (at.property, base.points.delta()) {
            (Some(property), _) => Field::Property(property),
            (None, Some(delta)) => Field::Offset(delta + i64::from(offset)),
            (None, None) => Field::Any,
        };
        self.sets
            .members(base.points.set())
            .iter()
            .map(|&site| Cell {
                site,
                region: at.region,
                field,
            })
            .collect()
    }

    /// The join of every cell `base + offset` may read; every word where a cell is unknown.
    fn load(
        &mut self,
        at: Access,
        base: AbstractValue,
        offset: i32,
        width: AbstractWord,
    ) -> AbstractValue {
        let cells = self.cells(at, base, offset);
        if cells.is_empty() || self.escaped {
            return AbstractValue::plain(width);
        }
        let mut loaded = AbstractValue::BOTTOM;
        for cell in cells {
            let any = Cell {
                field: Field::Any,
                ..cell
            };
            let (one, other) = (
                self.store.get(&cell).copied(),
                self.store.get(&any).copied(),
            );
            if one.is_none() && other.is_none() {
                return AbstractValue::plain(width);
            }
            let held = one
                .into_iter()
                .chain(other)
                .fold(AbstractValue::BOTTOM, |a, b| self.join(a, b));
            loaded = self.join(loaded, held);
        }
        AbstractValue {
            word: loaded.word.meet(width),
            points: loaded.points,
        }
    }

    /// Joins `value` into every cell `base + offset` may write (a weak update: the store is one
    /// for every run of the program).
    #[cold]
    fn store(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        for cell in self.cells(at, base, offset) {
            let old = self
                .store
                .get(&cell)
                .copied()
                .unwrap_or(AbstractValue::BOTTOM);
            let mut new = self.join(old, value);
            if new != old {
                let rounds = self.rounds.entry(cell).or_default();
                *rounds += 1;
                if *rounds > crate::typed_ir::WIDENING_ROUNDS {
                    new.word = AbstractWord::TOP;
                }
                self.store.insert(cell, new);
                self.grew = true;
            }
        }
    }

    /// The values either of two paths reaches.
    pub fn join(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        if a.word.is_bottom() {
            return b;
        }
        if b.word.is_bottom() {
            return a;
        }
        AbstractValue {
            word: a.word.join(b.word),
            points: self.sets.join(a.points, b.points),
        }
    }

    /// Runs `arm` as an arm that may not run.
    fn undecided_arm<T>(&mut self, arm: impl FnOnce(&mut Self) -> T) -> T {
        self.undecided += 1;
        let result = arm(self);
        self.undecided -= 1;
        result
    }

    fn word_op(
        &mut self,
        a: AbstractValue,
        b: AbstractValue,
        op: impl Fn(AbstractWord, AbstractWord) -> AbstractWord,
        points: impl Fn(Points, Points, AbstractWord, AbstractWord) -> Points,
    ) -> AbstractValue {
        AbstractValue {
            word: op(a.word, b.word),
            points: points(a.points, b.points, a.word, b.word),
        }
    }
}

/// A zero-extended load of a `T`: what a cell no store wrote may hold.
fn width_of<T>() -> AbstractWord {
    AbstractWord::width(u8::BITS * size_of::<T>() as u32)
}

impl Stage for Abstract {
    type Word = AbstractValue;
    type Proof = ();
    type Cond = AbstractCond;
    type Miss = ();
    type Imm = u64;

    fn site(&mut self, v: u64) -> u64 {
        v
    }
    fn constant(&mut self, bits: u64) -> AbstractValue {
        AbstractValue::constant(bits)
    }
    fn imm_word(&mut self, imm: u64) -> AbstractValue {
        AbstractValue::constant(imm)
    }
    fn load_u32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u32>())
    }
    fn load_u64(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u64>())
    }
    fn load_u8(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u8>())
    }
    fn load_u16(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u16>())
    }
    fn load_i8(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u32>())
    }
    fn load_i16(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u32>())
    }
    fn load_i32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u32>())
    }
    fn load_f32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u32>())
    }
    fn load_f64(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.load(at, base, offset, width_of::<u64>())
    }
    fn load_site(&mut self, at: Access, base: AbstractValue, offset: u64) -> AbstractValue {
        self.load(at, base, offset as i32, width_of::<u64>())
    }
    fn load_table(&mut self, _at: Access, _address: AbstractValue) -> AbstractValue {
        AbstractValue::TOP
    }
    fn store_u32(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        let value = AbstractValue::plain(value.word.low32());
        self.store(at, base, offset, value);
    }
    fn store_u64(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.store(at, base, offset, value);
    }
    fn store_u8(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        let value = AbstractValue::plain(value.word.and(width_of::<u8>()));
        self.store(at, base, offset, value);
    }
    fn store_u16(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        let value = AbstractValue::plain(value.word.and(width_of::<u16>()));
        self.store(at, base, offset, value);
    }
    fn store_f32(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.store_u32(at, base, offset, value);
    }
    fn store_f64(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.store(at, base, offset, value);
    }
    fn add(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::add, Points::add)
    }
    fn sub(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::sub, |a, _, _, b| a.offset_by(b, -1))
    }
    fn or(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::or, Points::retag)
    }
    fn and(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::and, Points::untag)
    }
    fn shr(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::shr, |_, _, _, _| Points::NONE)
    }
    fn mul_imm(&mut self, a: AbstractValue, imm: impl Into<u64>) -> AbstractValue {
        let imm = imm.into();
        AbstractValue {
            word: a.word.mul(AbstractWord::constant(imm)),
            points: a.points.scaled(),
        }
    }
    fn sar32_imm(&mut self, a: AbstractValue, shift: u32) -> AbstractValue {
        AbstractValue::plain(a.word.sar32(shift))
    }
    fn uextend32(&mut self, a: AbstractValue) -> AbstractValue {
        AbstractValue::plain(a.word.low32())
    }
    fn ult(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond {
        a.word.ult(b.word)
    }
    fn eq(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond {
        a.word.eq(b.word)
    }
    fn select(
        &mut self,
        cond: AbstractCond,
        then: AbstractValue,
        otherwise: AbstractValue,
    ) -> AbstractValue {
        match cond {
            AbstractCond::True => then,
            AbstractCond::False => otherwise,
            AbstractCond::Unknown => self.join(then, otherwise),
        }
    }
    fn f64_from_bits(&mut self, bits: AbstractValue) -> AbstractValue {
        AbstractValue::plain(bits.word)
    }
    fn box_number(&mut self, number: super::Float64<AbstractValue>) -> AbstractValue {
        let word = number.word().word;
        match word.as_constant() {
            Some(bits) => {
                AbstractValue::constant(crate::Value::number_inline(f64::from_bits(bits)).to_bits())
            }
            None => AbstractValue::TOP,
        }
    }
    fn f32_to_f64(&mut self, a: AbstractValue) -> AbstractValue {
        numeric::float_unary_word(a, |bits| f64::from(f32::from_bits(bits as u32)).to_bits())
    }
    fn f64_to_f32(&mut self, a: AbstractValue) -> AbstractValue {
        numeric::float_unary_word(a, |bits| u64::from((f64::from_bits(bits) as f32).to_bits()))
    }
    fn clamp_u8(&mut self, a: AbstractValue) -> AbstractValue {
        match a.word.as_constant() {
            Some(bits) => {
                AbstractValue::constant(u64::from(super::math::clamp_u8(f64::from_bits(bits))))
            }
            None => AbstractValue::plain(width_of::<u8>()),
        }
    }
    // A specializer's store barrier and watches are proved at publication; the analysis takes the
    // fast path as the code it derives facts for will.
    fn store_gate(
        &mut self,
        _space: super::StagedRecordSpace,
        _record_id: AbstractValue,
        _value: AbstractValue,
    ) -> AbstractCond {
        AbstractCond::Unknown
    }
    fn immediate_store_open(&mut self) -> AbstractCond {
        AbstractCond::Unknown
    }
    fn assumption(&mut self, _watch: u64) -> AbstractCond {
        AbstractCond::Unknown
    }
    fn not(&mut self, cond: AbstractCond) -> AbstractCond {
        cond.not()
    }
    fn any(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        a.or(b)
    }
    fn pick(
        &mut self,
        cond: AbstractCond,
        then: AbstractCond,
        otherwise: AbstractCond,
    ) -> AbstractCond {
        cond.pick(then, otherwise)
    }
    fn number_truthy(&mut self, bits: AbstractValue) -> AbstractCond {
        match bits.word.as_constant() {
            Some(bits) => AbstractCond::of(crate::vm::operations::number_truthiness(
                &mut crate::vm::operations::NumberF64Stage,
                f64::from_bits(bits),
            )),
            None => AbstractCond::Unknown,
        }
    }
    fn shape_in(&mut self, shape: AbstractValue, shapes: &[u32]) -> AbstractCond {
        let inside =
            |bits: u64| u32::try_from(bits).is_ok_and(|bits| shapes.binary_search(&bits).is_ok());
        match shape.word.as_constant() {
            Some(bits) => AbstractCond::of(inside(bits)),
            // `shapes` is sorted: none lies in the word's interval where the first at or above its low
            // end is past its high end.
            None if shapes
                .get(shapes.partition_point(|&s| u64::from(s) < shape.word.low()))
                .is_none_or(|&s| u64::from(s) > shape.word.high()) =>
            {
                AbstractCond::False
            }
            None => AbstractCond::Unknown,
        }
    }
    fn shape_in_site(&mut self, shape: AbstractValue, shapes: &[u32]) -> AbstractCond {
        self.shape_in(shape, shapes)
    }
    fn choose(
        &mut self,
        cond: AbstractCond,
        then: impl FnOnce(&mut Self) -> AbstractValue,
        otherwise: impl FnOnce(&mut Self) -> AbstractValue,
    ) -> AbstractValue {
        match cond {
            AbstractCond::True => then(self),
            AbstractCond::False => otherwise(self),
            AbstractCond::Unknown => {
                let a = self.undecided_arm(then);
                let b = self.undecided_arm(otherwise);
                self.join(a, b)
            }
        }
    }
    /// Both arms where the condition is undecided; the whole leaves only where every arm that may
    /// run leaves.
    fn choose_leaving(
        &mut self,
        cond: AbstractCond,
        then: impl FnOnce(&mut Self) -> Option<AbstractValue>,
        otherwise: impl FnOnce(&mut Self) -> Option<AbstractValue>,
    ) -> Option<AbstractValue> {
        match cond {
            AbstractCond::True => then(self),
            AbstractCond::False => otherwise(self),
            AbstractCond::Unknown => {
                let a = self.undecided_arm(then);
                let b = self.undecided_arm(otherwise);
                match (a, b) {
                    (Some(a), Some(b)) => Some(self.join(a, b)),
                    (one, other) => one.or(other),
                }
            }
        }
    }
    /// Leaves only where the condition fails on every run; else the row goes on, as the code the
    /// facts are for goes on past its guard.
    fn guard(&mut self, cond: AbstractCond, _miss: ()) -> Option<()> {
        (cond != AbstractCond::False).then_some(())
    }
    fn known(&self, cond: AbstractCond) -> Option<bool> {
        cond.known()
    }
    fn table(&mut self, table: Table) -> AbstractValue {
        AbstractValue {
            word: AbstractWord::TOP,
            points: Points::table(table),
        }
    }
    /// The loop's state joined over every iteration until it stops growing; past the widening
    /// rounds an unsettled word widens to every word, so the loop settles.
    fn loop_words<const N: usize>(
        &mut self,
        init: [AbstractValue; N],
        mut body: impl FnMut(&mut Self, [AbstractValue; N]) -> (AbstractCond, [AbstractValue; N]),
    ) -> [AbstractValue; N] {
        let mut state = init;
        for round in 0u32.. {
            let (_, next) = self.undecided_arm(|stage| body(stage, state));
            let mut joined = state;
            for (index, slot) in joined.iter_mut().enumerate() {
                *slot = self.join(state[index], next[index]);
                if round >= u32::from(crate::typed_ir::WIDENING_ROUNDS) && *slot != state[index] {
                    slot.word = AbstractWord::TOP;
                }
            }
            if joined == state {
                break;
            }
            state = joined;
        }
        state
    }
}
