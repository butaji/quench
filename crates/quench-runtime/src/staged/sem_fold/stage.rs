//! `Stage` of the summary: each operation notes the primitive it is and runs on the abstract stage. The stage's
//! defaults (a store's private form, a condition's `all`, the windows) run through these operations, so they are
//! summarized too.

use super::{Primitive, Summarized, Summary};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use crate::staged::region::{Access, Region};
use crate::staged::stage::{LoadCell, StoreCell};
use crate::staged::{AllocKind, ArenaStage, CallKind, Float64, Resolve, Stage, StagedRecordSpace, Table};
use quench_rows::ShapeId;

impl<S: Summary> Stage for Summarized<S> {
    type Proof = ();
    type Cond = AbstractCond;
    type Miss = ();
    type Imm = u64;

    fn call(&mut self, kind: CallKind) {
        self.note(Primitive::Call(kind));
        Stage::call(&mut self.inner, kind);
    }
    fn allocate(&mut self, kind: AllocKind) {
        self.note(Primitive::Allocate(kind));
        Stage::allocate(&mut self.inner, kind);
    }
    fn heap_read(&mut self) {
        self.note(Primitive::HeapRead);
        Stage::heap_read(&mut self.inner);
    }
    fn heap_write(&mut self) {
        self.note(Primitive::HeapWrite);
        Stage::heap_write(&mut self.inner);
    }

    fn site(&mut self, v: u64) -> u64 {
        self.inner.site(v)
    }
    fn constant(&mut self, bits: u64) -> AbstractValue {
        self.inner.constant(bits)
    }
    fn imm_word(&mut self, imm: u64) -> AbstractValue {
        self.inner.imm_word(imm)
    }

    fn load_cell(&mut self, cell: LoadCell, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_cell(cell, at, base, offset)
    }
    fn store_cell(&mut self, cell: StoreCell, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_cell(cell, at, base, offset, value);
    }

    fn load_u32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_u32(at, base, offset)
    }
    fn load_u64(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_u64(at, base, offset)
    }
    fn load_u8(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_u8(at, base, offset)
    }
    fn load_u16(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_u16(at, base, offset)
    }
    fn load_i8(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_i8(at, base, offset)
    }
    fn load_i16(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_i16(at, base, offset)
    }
    fn load_i32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_i32(at, base, offset)
    }
    fn load_f32(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_f32(at, base, offset)
    }
    fn load_f64(&mut self, at: Access, base: AbstractValue, offset: i32) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_f64(at, base, offset)
    }
    fn load_site(&mut self, at: Access, base: AbstractValue, offset: u64) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_site(at, base, offset)
    }
    fn load_table(&mut self, at: Access, address: AbstractValue) -> AbstractValue {
        self.note(Primitive::Load(at.region));
        self.inner.load_table(at, address)
    }

    fn store_u32(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_u32(at, base, offset, value);
    }
    fn store_u64(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_u64(at, base, offset, value);
    }
    fn store_u8(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_u8(at, base, offset, value);
    }
    fn store_u16(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_u16(at, base, offset, value);
    }
    fn store_f32(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_f32(at, base, offset, value);
    }
    fn store_f64(&mut self, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) {
        self.note(Primitive::Store(at.region));
        self.inner.store_f64(at, base, offset, value);
    }
    fn store_gate(
        &mut self,
        space: StagedRecordSpace,
        record_id: AbstractValue,
        value: AbstractValue,
    ) -> AbstractCond {
        self.note(Primitive::Load(Region::HeapMeta));
        self.inner.store_gate(space, record_id, value)
    }
    fn immediate_store_open(&mut self) -> AbstractCond {
        self.inner.immediate_store_open()
    }
    fn guard(&mut self, cond: AbstractCond, miss: ()) -> Option<()> {
        self.note(Primitive::Guard);
        self.inner.guard(cond, miss)
    }
    fn known(&self, cond: AbstractCond) -> Option<bool> {
        self.inner.known(cond)
    }

    fn sar32_imm(&mut self, a: AbstractValue, shift: u32) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.sar32_imm(a, shift)
    }
    fn mul_imm(&mut self, a: AbstractValue, imm: impl Into<u64>) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.mul_imm(a, imm)
    }
    fn ult(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.ult(a, b)
    }
    fn eq(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.eq(a, b)
    }
    fn uextend32(&mut self, a: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.uextend32(a)
    }
    fn select(
        &mut self,
        cond: AbstractCond,
        then: AbstractValue,
        otherwise: AbstractValue,
    ) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.select(cond, then, otherwise)
    }
    fn f64_from_bits(&mut self, bits: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.f64_from_bits(bits)
    }
    fn box_number(&mut self, number: Float64<AbstractValue>) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.box_number(number)
    }
    fn clamp_u8(&mut self, a: AbstractValue) -> AbstractValue {
        self.note(Primitive::Alu);
        self.inner.clamp_u8(a)
    }
    fn not(&mut self, cond: AbstractCond) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.not(cond)
    }
    fn any(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.any(a, b)
    }
    fn pick(
        &mut self,
        cond: AbstractCond,
        then: AbstractCond,
        otherwise: AbstractCond,
    ) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.pick(cond, then, otherwise)
    }
    fn number_truthy(&mut self, bits: AbstractValue) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.number_truthy(bits)
    }
    fn shape_in(&mut self, shape: AbstractValue, shapes: &[ShapeId]) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.shape_in(shape, shapes)
    }
    fn shape_in_site(&mut self, shape: AbstractValue, shapes: &[ShapeId]) -> AbstractCond {
        self.note(Primitive::Alu);
        self.inner.shape_in_site(shape, shapes)
    }

    fn choose(
        &mut self,
        cond: AbstractCond,
        then: impl FnOnce(&mut Self) -> AbstractValue,
        otherwise: impl FnOnce(&mut Self) -> AbstractValue,
    ) -> AbstractValue {
        self.choose_of(cond, then, otherwise)
    }
    fn loop_words<const N: usize>(
        &mut self,
        init: [AbstractValue; N],
        body: impl FnMut(&mut Self, [AbstractValue; N]) -> (AbstractCond, [AbstractValue; N]),
    ) -> [AbstractValue; N] {
        self.loop_words_of(init, body)
    }
}

impl<S: Summary> ArenaStage for Summarized<S> {
    fn table(&mut self, table: Table, resolve: Resolve) -> AbstractValue {
        self.inner.table(table, resolve)
    }
}
