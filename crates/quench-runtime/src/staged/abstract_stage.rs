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
use super::region::Access;
use super::{Stage, Table};
use crate::typed_ir::{IntRange, Reals};
use std::collections::HashMap;

#[path = "abstract_stage/math_reals.rs"]
mod math_reals;
#[path = "abstract_stage/numeric.rs"]
mod numeric;
#[path = "abstract_stage/points.rs"]
mod points;
#[path = "abstract_stage/refine.rs"]
pub mod refine;
#[path = "abstract_stage/store.rs"]
mod store;
pub use numeric::{int_range, int_value, int_word};
pub use points::{AbstractValue, Points, Site, SiteSet};
use store::Cell;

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
    pub(super) readers: super::abstract_program::Readers,
    /// What rows the stage does not run may have written (`Escape`).
    escaped: Escape,
    /// Each allocation site's position and what it makes, by site (`abstract_objects`).
    pub(super) sites: Vec<(super::abstract_objects::Position, super::Allocation)>,
    pub(super) site_index: HashMap<super::abstract_objects::Position, Site>,
    /// The program's objects (`abstract_objects`).
    pub(super) objects: super::abstract_objects::Objects,
    /// How many times each cell grew: past `WIDENING_ROUNDS` a growing cell holds any word.
    rounds: crate::dataflow::Widening<Cell>,
    /// The program's bindings (`abstract_bindings`).
    bindings: super::abstract_bindings::Bindings,
    /// The relation the running row compared and did not decide, for its jump (`refine`).
    pending: Option<refine::Pending>,
    /// Whether a guard the words did not decide ran since the driver last asked (`Abstract::missed`):
    /// the row may leave at its miss on some run.
    missable: bool,
    /// Whether an int32 counter step (`± 1`) that may overflow is taken as a Stable fact: its
    /// overflow is assumed away, under the dependency the interpreter retires on the overflowing
    /// update (`Vm::retire_int_speculation`). Off in a closed-world solve, whose facts are Static.
    speculate: bool,
    /// Whether the running row assumed such a step (`Abstract::speculated`).
    speculated: bool,
    /// The global names the host of a closed program binds, sorted (`Abstract::close_host`): a
    /// read of a name neither the program nor the host binds raises.
    pub(super) host_names: Option<Vec<Box<str>>>,
    pub(super) scalar_calls: bool,
    pub(super) bare: Option<super::abstract_host::Bare>,
}

crate::projection!(Abstract => Emit);

/// What steps the stage did not run may have written, a state that only grows: nothing, the heap's
/// records (a write that runs no guest code and names no environment storage), or every cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Escape {
    #[default]
    None,
    Records,
    All,
}

impl Abstract {
    /// The entry has no caller unless re-entered. Other bodies require
    /// a whole-program proof that no call inspects the count.
    pub fn unobserved_return_count(&self, function: u32) -> bool {
        self.scalar_calls || self.bindings().once == Some(function)
    }

    /// The stage of an open-world solve of one function, as the interpreter runs it: the heap and
    /// every callee are the rest of the program's, so every load and every call result is any
    /// word (`escape`). With `speculate`, counter steps are Stable int32 facts (`speculate`).
    #[cold]
    pub fn open(speculate: bool) -> Self {
        let mut stage = Self {
            speculate,
            ..Self::default()
        };
        stage.escape();
        stage
    }

    /// Whether the rows run since the last ask assumed a counter step does not overflow: their
    /// facts are Stable under the overflow's retirement, not Static.
    pub fn speculated(&mut self) -> bool {
        std::mem::take(&mut self.speculated)
    }

    /// Whether a guard the words did not decide ran since the last ask: the row may leave at its miss.
    pub fn missed(&mut self) -> bool {
        std::mem::take(&mut self.missable)
    }

    /// Whether the running row is inside an arm whose condition the stage did not decide.
    pub fn undecided(&self) -> bool {
        self.undecided > 0
    }

    /// Whether the store grew since the last call, which resets the answer.
    pub fn grew(&mut self) -> bool {
        std::mem::take(&mut self.grew)
    }

    /// The relation the running row left undecided, which a jump reads once.
    pub fn take_pending(&mut self) -> Option<refine::Pending> {
        self.pending.take()
    }

    /// The program's bindings.
    pub(super) fn bindings(&self) -> &super::abstract_bindings::Bindings {
        &self.bindings
    }

    pub(super) fn bindings_mut(&mut self) -> &mut super::abstract_bindings::Bindings {
        &mut self.bindings
    }

    /// Starts the solve of `program`: its bindings, none stored yet.
    #[cold]
    pub fn bind_program(&mut self, program: &crate::ResidualProgram) {
        self.scalar_calls = false;
        self.bind_globals(program);
        self.bindings = super::abstract_bindings::Bindings::of(program);
        self.objects = super::abstract_objects::Objects::of(program);
    }

    /// Whether a step the stage does not run may have written any heap record.
    pub(super) fn escaped(&self) -> bool {
        self.escaped != Escape::None
    }

    /// Whether a step the stage does not run may have written any binding: only guest code it may
    /// have run, or a write of environment storage, reaches one (`Escape::All`).
    pub(super) fn bindings_escaped(&self) -> bool {
        self.escaped == Escape::All
    }

    /// Records that a program store grew.
    pub(super) fn mark_grown(&mut self) {
        self.grew = true;
    }

    /// Records that a step the stage did not run may have written any cell, bindings included.
    pub fn escape(&mut self) {
        self.escape_to(Escape::All);
    }

    /// Records what a step the stage did not run may have written, as its effect row says: guest
    /// code it may run, or environment storage, reaches every cell; other heap writes reach records alone.
    pub(super) fn escape_by(&mut self, effects: super::effects::Effects) {
        let all = effects.may_call_js || effects.writes.contains(super::region::Region::Cells);
        if all {
            self.escape_to(Escape::All);
        } else if effects.writes_heap() {
            self.escape_to(Escape::Records);
        }
    }

    fn escape_to(&mut self, escape: Escape) {
        if escape > self.escaped {
            self.grew = true;
            self.escaped = escape;
        }
    }

    /// The record the allocation at `at` (function, pc) makes: its site's, one per position.
    #[cold]
    pub fn allocate(&mut self, at: (u32, u32), allocation: super::Allocation) -> AbstractValue {
        let position = super::abstract_objects::Position::Allocation(at.0, at.1);
        let site = self.site_at(position, allocation);
        self.record_of(site, AbstractWord::TOP)
    }

    /// What the allocation of `site` makes.
    pub fn allocation(&self, site: Site) -> super::Allocation {
        self.sites[site as usize].1
    }

    /// Runs `arm` as an arm that may not run.
    fn undecided_arm<T>(&mut self, arm: impl FnOnce(&mut Self) -> T) -> T {
        self.enter_undecided();
        let result = arm(self);
        self.leave_undecided();
        result
    }

    /// Enters an arm that may not run: its frame writes are weak until `leave_undecided`.
    pub fn enter_undecided(&mut self) {
        self.undecided += 1;
    }

    /// Leaves the arm `enter_undecided` entered.
    pub fn leave_undecided(&mut self) {
        self.undecided -= 1;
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
            reals: Reals::ANY,
            ints: IntRange::FULL,
        }
    }
}

/// A zero-extended load of a `T`: what a cell no store wrote may hold.
fn width_of<T>() -> AbstractWord {
    AbstractWord::width(u8::BITS * size_of::<T>() as u32)
}

impl crate::staged::machine::Machine for Abstract {
    type Word = AbstractValue;
}

impl Stage for Abstract {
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
        self.word_op(a, b, |x, y| x + y, Points::add)
    }
    fn sub(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, |x, y| x - y, |a, _, _, b| a.offset_by(b, -1))
    }
    fn or(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::or, Points::retag)
    }
    fn and(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, AbstractWord::and, Points::untag)
    }
    fn shr(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractValue {
        self.word_op(a, b, |x, y| x >> y, |_, _, _, _| Points::NONE)
    }
    fn mul_imm(&mut self, a: AbstractValue, imm: impl Into<u64>) -> AbstractValue {
        let imm = imm.into();
        AbstractValue {
            word: a.word * AbstractWord::constant(imm),
            points: a.points.scaled(),
            reals: Reals::ANY,
            ints: IntRange::FULL,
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
    /// The negation of an undecided relation is its jump's other edge.
    fn not(&mut self, cond: AbstractCond) -> AbstractCond {
        if let Some(pending) = self.pending.as_mut() {
            pending.holds = !pending.holds;
        }
        cond.not()
    }
    fn any(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.pending = None;
        a.or(b)
    }
    fn pick(
        &mut self,
        cond: AbstractCond,
        then: AbstractCond,
        otherwise: AbstractCond,
    ) -> AbstractCond {
        self.pending = None;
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
        self.missable |= cond.known().is_none();
        (cond != AbstractCond::False).then_some(())
    }
    fn known(&self, cond: AbstractCond) -> Option<bool> {
        cond.known()
    }
    fn table(&mut self, table: Table) -> AbstractValue {
        AbstractValue {
            word: AbstractWord::TOP,
            points: Points::table(table),
            reals: Reals::ANY,
            ints: IntRange::FULL,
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
                if crate::dataflow::widens_at(round + 1) && *slot != state[index] {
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
