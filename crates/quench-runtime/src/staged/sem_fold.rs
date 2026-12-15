//! A summary instance of `Stage`: a row run over `Folded<S>` sums, primitive by primitive, what the summary `S` says
//! of each primitive it runs. The two summaries are the effects (`sem_effects`) and the cost (`sem_cost`), so each
//! row's declaration (its loads, stores, calls, allocations, guards) is read by both from one run. A condition's arms
//! join (`Summary::either`); the statements around them follow (`Summary::then`).

use super::region::{Access, Region};
use super::wasm::Width;
use super::{AllocKind, CallKind, Float64, Stage, StagedRecordSpace, Table};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;
use super::machine::Machine;

/// One primitive a row runs. A summary says what it does: `sem_effects::Primitive::effects`, `sem_cost`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitive {
    /// Arithmetic, a comparison, a bit operation or a select: computes a word or condition, no memory.
    Alu,
    /// A word loaded from memory in `Region`.
    Load(Region),
    /// A word stored to memory in `Region`.
    Store(Region),
    /// The row reads the heap (`Stage::heap_read`).
    HeapRead,
    /// The row writes the heap (`Stage::heap_write`).
    HeapWrite,
    /// A guard that may leave the row at its miss.
    Guard,
    /// A loop: the row leaves the straight line.
    Loop,
    Call(CallKind),
    Allocate(AllocKind),
}

/// A summary of a row's primitives: one value per primitive, combined along the row and across the arms of a
/// condition.
pub trait Summary: Copy + Default {
    /// The summary of one primitive.
    fn of(primitive: Primitive) -> Self;
    /// Two primitives run one after the other.
    fn then(self, next: Self) -> Self;
    /// Two arms of a condition, one of which runs.
    fn either(self, other: Self) -> Self;
}

/// An operand the summaries do not price: a constant or a site hole.
#[derive(Clone, Copy, Debug)]
pub struct Hole;

impl From<u64> for Hole {
    fn from(_: u64) -> Self {
        Hole
    }
}
impl From<u32> for Hole {
    fn from(_: u32) -> Self {
        Hole
    }
}

/// The stage that sums a summary over a row: each primitive a row runs is folded into `total`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Folded<S: Summary> {
    total: S,
}

crate::projection!([S: Summary] Folded<S> => Concrete);

impl<S: Summary> Folded<S> {
    /// The summary of everything the row has run.
    pub fn summary(&self) -> S {
        self.total
    }

    fn note(&mut self, primitive: Primitive) {
        self.total = self.total.then(S::of(primitive));
    }

    /// The summary of the arm `run` runs, which leaves `total` as it was.
    fn arm(&mut self, run: impl FnOnce(&mut Self)) -> S {
        let outer = std::mem::take(&mut self.total);
        run(self);
        std::mem::replace(&mut self.total, outer)
    }
}

impl<S: Summary> Machine for Folded<S> {
    type Word = ();

    fn operate(&mut self, _operator: IntegerBinary, _width: Width, _left: (), _right: ()) {
        self.note(Primitive::Alu);
    }

    fn convert(&mut self, _operator: ScalarConversionOperator, _value: ()) {
        self.note(Primitive::Alu);
    }
}

impl<S: Summary> Stage for Folded<S> {
    type Proof = ();
    type Cond = ();
    type Miss = ();
    type Imm = Hole;

    fn site(&mut self, _v: u64) -> Hole {
        Hole
    }
    fn constant(&mut self, _bits: u64) {}
    fn imm_word(&mut self, _imm: Hole) {}
    fn table(&mut self, _table: Table) {}
    fn load_u32(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_u64(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_u8(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_u16(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_site(&mut self, at: Access, _base: (), _offset: Hole) {
        self.note(Primitive::Load(at.region));
    }
    fn load_table(&mut self, at: Access, _address: ()) {
        self.note(Primitive::Load(at.region));
    }
    fn load_i8(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_i16(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_i32(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_f32(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn load_f64(&mut self, at: Access, _base: (), _offset: i32) {
        self.note(Primitive::Load(at.region));
    }
    fn store_u32(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_u64(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_u8(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_u16(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_f32(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_f64(&mut self, at: Access, _base: (), _offset: i32, _value: ()) {
        self.note(Primitive::Store(at.region));
    }
    fn store_gate(&mut self, _space: StagedRecordSpace, _record_id: (), _value: ()) {
        self.note(Primitive::Load(Region::HeapMeta));
    }
    fn immediate_store_open(&mut self) {}
    fn assumption(&mut self, _watch: Hole) {
        self.note(Primitive::Guard);
    }
    fn guard(&mut self, _cond: (), _miss: ()) -> Option<()> {
        self.note(Primitive::Guard);
        Some(())
    }
    fn known(&self, _cond: ()) -> Option<bool> {
        None
    }
    fn sar32_imm(&mut self, _a: (), _shift: u32) {
        self.note(Primitive::Alu);
    }
    fn ult(&mut self, _a: (), _b: ()) {
        self.note(Primitive::Alu);
    }
    fn eq(&mut self, _a: (), _b: ()) {
        self.note(Primitive::Alu);
    }
    fn uextend32(&mut self, _a: ()) {
        self.note(Primitive::Alu);
    }
    fn select(&mut self, _cond: (), _then: (), _otherwise: ()) {
        self.note(Primitive::Alu);
    }
    fn f64_from_bits(&mut self, _bits: ()) {
        self.note(Primitive::Alu);
    }
    fn box_number(&mut self, _number: Float64<()>) {
        self.note(Primitive::Alu);
    }
    fn clamp_u8(&mut self, _a: ()) {
        self.note(Primitive::Alu);
    }
    fn not(&mut self, _cond: ()) {
        self.note(Primitive::Alu);
    }
    fn any(&mut self, _a: (), _b: ()) {
        self.note(Primitive::Alu);
    }
    fn pick(&mut self, _cond: (), _then: (), _otherwise: ()) {
        self.note(Primitive::Alu);
    }
    fn number_truthy(&mut self, _bits: ()) {
        self.note(Primitive::Alu);
    }
    fn shape_in(&mut self, _shape: (), _shapes: &[u32]) {
        self.note(Primitive::Alu);
    }
    fn shape_in_site(&mut self, _shape: (), _shapes: &[u32]) {
        self.note(Primitive::Alu);
    }
    fn call(&mut self, kind: CallKind) {
        self.note(Primitive::Call(kind));
    }
    fn allocate(&mut self, kind: AllocKind) {
        self.note(Primitive::Allocate(kind));
    }
    fn heap_read(&mut self) {
        self.note(Primitive::HeapRead);
    }
    fn heap_write(&mut self) {
        self.note(Primitive::HeapWrite);
    }
    /// Both arms summarized from nothing: the row's cost is the worse arm, its effects either arm's.
    fn choose(&mut self, _cond: (), then: impl FnOnce(&mut Self), otherwise: impl FnOnce(&mut Self)) {
        let taken = self.arm(then);
        let other = self.arm(otherwise);
        self.total = self.total.then(taken.either(other));
    }
    /// The body is emitted once, so its summary is taken once.
    fn loop_words<const N: usize>(
        &mut self,
        _init: [(); N],
        mut body: impl FnMut(&mut Self, [(); N]) -> ((), [(); N]),
    ) -> [(); N] {
        self.note(Primitive::Loop);
        body(self, [(); N]);
        [(); N]
    }
}
