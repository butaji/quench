//! `Stage` of the summary: each operation notes the primitive it is and runs on the abstract stage. The stage's
//! defaults (a store's private form, a condition's `all`, the windows) run through these operations, so they are
//! summarized too.

use super::{Primitive, Summarized, Summary};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::abstract_word::AbstractCond;
use crate::staged::region::{Access, Region};
use crate::staged::stage::{LoadCell, StoreCell};
use crate::staged::{AllocKind, ArenaStage, CallKind, Float64, Resolve, Stage, StagedRecordSpace, Table};
use quench_edge::ShapeId;

impl<S: Summary> Stage for Summarized<S> {
    type Proof = ();
    type Cond = AbstractCond;
    type Miss = ();
    type Imm = u64;

    forward_stage! {
        to self.inner;
        via core::convert::identity;
        lower core::convert::identity, core::convert::identity;
        lift core::convert::identity, core::convert::identity;
        mut {
            fn call(&mut self, kind: CallKind) => pass, note Self::note, Primitive::Call(kind);
            fn heap_read(&mut self) => pass, note Self::note, Primitive::HeapRead;
            fn heap_write(&mut self) => pass, note Self::note, Primitive::HeapWrite;
            fn load_cell(&mut self, cell: LoadCell, at: Access, base: AbstractValue, offset: i32) -> AbstractValue => pass, note Self::note, Primitive::Load(at.region);
            fn load_site(&mut self, at: Access, base: AbstractValue, offset: u64) -> AbstractValue => pass, note Self::note, Primitive::Load(at.region);
            fn load_table(&mut self, at: Access, address: AbstractValue) -> AbstractValue => pass, note Self::note, Primitive::Load(at.region);
            fn store_cell(&mut self, cell: StoreCell, at: Access, base: AbstractValue, offset: i32, value: AbstractValue) => pass, note Self::note, Primitive::Store(at.region);
            fn store_gate(&mut self, space: StagedRecordSpace, record_id: AbstractValue, value: AbstractValue) -> AbstractCond => pass, note Self::note, Primitive::Load(Region::HeapMeta);
            fn guard(&mut self, cond: AbstractCond, miss: ()) -> Option<()> => pass, note Self::note, Primitive::Guard;
            fn sar32_imm(&mut self, a: AbstractValue, shift: u32) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn mul_imm(&mut self, a: AbstractValue, imm: impl Into<u64>) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn ult(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn eq(&mut self, a: AbstractValue, b: AbstractValue) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn uextend32(&mut self, a: AbstractValue) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn select(&mut self, cond: AbstractCond, then: AbstractValue, otherwise: AbstractValue) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn f64_from_bits(&mut self, bits: AbstractValue) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn box_number(&mut self, number: Float64<AbstractValue>) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn clamp_u8(&mut self, a: AbstractValue) -> AbstractValue => pass, note Self::note, Primitive::Alu;
            fn not(&mut self, cond: AbstractCond) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn any(&mut self, a: AbstractCond, b: AbstractCond) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn pick(&mut self, cond: AbstractCond, then: AbstractCond, otherwise: AbstractCond) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn number_truthy(&mut self, bits: AbstractValue) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn shape_in(&mut self, shape: AbstractValue, shapes: &[ShapeId]) -> AbstractCond => pass, note Self::note, Primitive::Alu;
            fn shape_in_site(&mut self, shape: AbstractValue, shapes: &[ShapeId]) -> AbstractCond => pass, note Self::note, Primitive::Alu;
        }
        shared {}
    }

    fn allocate(&mut self, kind: AllocKind) {
        self.note(Primitive::Allocate(kind));
        Stage::allocate(&mut self.inner, kind);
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

    fn immediate_store_open(&mut self) -> AbstractCond {
        self.inner.immediate_store_open()
    }
    fn known(&self, cond: AbstractCond) -> Option<bool> {
        self.inner.known(cond)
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
