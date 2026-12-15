//! `Stage` of the product: each word, condition and immediate is the pair of the inner stage's and
//! the abstract stage's, and each operation runs on both halves. Control, spans and call windows
//! go to their own files; this file is the impl's one table of operations.

use super::spans::{split_passed, split_span};
use super::{Guided, GuidedCond, GuidedImm, GuidedWord};
use crate::staged::region::Access;
use crate::staged::spans::UnitSpan;
use crate::staged::{AllocKind, CallKind, Float64, ImageWord, NumberFact, Passed, Stage, StagedRecordSpace, Table};
use crate::staged::machine::Machine;
use crate::staged::wasm::Width;
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

impl<S: Stage> Machine for Guided<S> {
    type Word = GuidedWord<S>;

    fn operate(
        &mut self,
        operator: IntegerBinary,
        width: Width,
        a: Self::Word,
        b: Self::Word,
    ) -> Self::Word {
        paired!(self, operate, (operator, width, a.0, b.0), (operator, width, a.1, b.1))
    }

    fn convert(&mut self, operator: ScalarConversionOperator, value: Self::Word) -> Self::Word {
        paired!(self, convert, (operator, value.0), (operator, value.1))
    }
}

impl<S: Stage> Stage for Guided<S> {
    type Proof = S::Proof;
    type Cond = GuidedCond<S>;
    type Miss = S::Miss;
    type Imm = GuidedImm<S::Imm>;
    fn call(&mut self, kind: CallKind) {
        self.inner().call(kind);
        self.abstract_op(|f| Stage::call(f, kind));
    }
    fn allocate(&mut self, kind: AllocKind) {
        self.inner().allocate(kind);
        self.abstract_op(|f| Stage::allocate(f, kind));
    }
    fn heap_read(&mut self) {
        self.inner().heap_read();
        self.abstract_op(|f| Stage::heap_read(f));
    }
    fn heap_write(&mut self) {
        self.inner().heap_write();
        self.abstract_op(|f| Stage::heap_write(f));
    }

    fn site(&mut self, v: u64) -> Self::Imm {
        GuidedImm {
            inner: self.inner().site(v),
            bits: v,
        }
    }
    fn shape_site(&mut self, shape: u32) -> Self::Imm {
        let inner = self.inner().shape_site(shape);
        let bits = self.abstract_op(|f| f.shape_site(shape));
        GuidedImm { inner, bits }
    }
    fn image_word(&mut self, word: ImageWord, key: u32) -> Self::Imm {
        let inner = self.inner().image_word(word, key);
        let bits = self.abstract_op(|f| f.image_word(word, key));
        GuidedImm { inner, bits }
    }
    fn constant(&mut self, bits: u64) -> Self::Word {
        paired!(self, constant, (bits), (bits))
    }
    fn imm_word(&mut self, imm: Self::Imm) -> Self::Word {
        paired!(self, imm_word, (imm.inner), (imm.bits))
    }

    fn load_u32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_u32, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_u64(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_u64, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_u8(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_u8, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_u16(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_u16, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_i8(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_i8, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_i16(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_i16, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_i32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_i32, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_f32(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_f32, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_f64(&mut self, at: Access, base: Self::Word, offset: i32) -> Self::Word {
        paired!(self, load_f64, (at, base.0, offset), (at, base.1, offset))
    }
    fn load_site(&mut self, at: Access, base: Self::Word, offset: Self::Imm) -> Self::Word {
        paired!(
            self,
            load_site,
            (at, base.0, offset.inner),
            (at, base.1, offset.bits)
        )
    }
    fn load_table(&mut self, at: Access, address: Self::Word) -> Self::Word {
        paired!(self, load_table, (at, address.0), (at, address.1))
    }

    fn store_u32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_u32,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_u64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_u64,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_u8(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_u8,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_u16(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_u16,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_f32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_f32,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_f64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_f64,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_private_u32(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_private_u32,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }
    fn store_private_u64(&mut self, at: Access, base: Self::Word, offset: i32, value: Self::Word) {
        paired!(
            self,
            store_private_u64,
            (at, base.0, offset, value.0),
            (at, base.1, offset, value.1)
        );
    }

    fn mul_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, mul_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn add_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, add_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn and_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, and_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn or_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Word {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, or_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn shr_imm(&mut self, a: Self::Word, shift: impl Into<Self::Imm>) -> Self::Word {
        let shift: GuidedImm<S::Imm> = shift.into();
        paired!(self, shr_imm, (a.0, shift.inner), (a.1, shift.bits))
    }
    fn eq_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, eq_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn ne_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, ne_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn ugt_imm(&mut self, a: Self::Word, imm: impl Into<Self::Imm>) -> Self::Cond {
        let imm: GuidedImm<S::Imm> = imm.into();
        paired!(self, ugt_imm, (a.0, imm.inner), (a.1, imm.bits))
    }
    fn sar32_imm(&mut self, a: Self::Word, shift: u32) -> Self::Word {
        paired!(self, sar32_imm, (a.0, shift), (a.1, shift))
    }
    fn uextend32(&mut self, a: Self::Word) -> Self::Word {
        paired!(self, uextend32, a)
    }
    fn ult(&mut self, a: Self::Word, b: Self::Word) -> Self::Cond {
        paired!(self, ult, a, b)
    }
    fn eq(&mut self, a: Self::Word, b: Self::Word) -> Self::Cond {
        paired!(self, eq, a, b)
    }
    fn select(&mut self, cond: Self::Cond, then: Self::Word, otherwise: Self::Word) -> Self::Word {
        paired!(self, select, cond, then, otherwise)
    }
    fn table(&mut self, table: Table) -> Self::Word {
        paired!(self, table, (table), (table))
    }
    fn f64_from_bits(&mut self, bits: Self::Word) -> Self::Word {
        paired!(self, f64_from_bits, bits)
    }
    fn box_number(&mut self, number: Float64<Self::Word>) -> Self::Word {
        let (inner, abstract_word) = number.word();
        paired!(
            self,
            box_number,
            (Float64::by_fact(inner, NumberFact::float64_home())),
            (Float64::by_fact(abstract_word, NumberFact::float64_home()))
        )
    }
    fn clamp_u8(&mut self, a: Self::Word) -> Self::Word {
        paired!(self, clamp_u8, a)
    }
    fn number_truthy(&mut self, bits: Self::Word) -> Self::Cond {
        paired!(self, number_truthy, bits)
    }
    fn shape_in(&mut self, shape: Self::Word, shapes: &[u32]) -> Self::Cond {
        paired!(self, shape_in, (shape.0, shapes), (shape.1, shapes))
    }
    fn shape_in_site(&mut self, shape: Self::Word, shapes: &[u32]) -> Self::Cond {
        paired!(self, shape_in_site, (shape.0, shapes), (shape.1, shapes))
    }

    fn store_gate(
        &mut self,
        space: StagedRecordSpace,
        record_id: Self::Word,
        value: Self::Word,
    ) -> Self::Cond {
        paired!(
            self,
            store_gate,
            (space, record_id.0, value.0),
            (space, record_id.1, value.1)
        )
    }
    fn held_store_gate(
        &mut self,
        space: StagedRecordSpace,
        record_id: Self::Word,
        value: Self::Word,
    ) -> Self::Cond {
        paired!(
            self,
            held_store_gate,
            (space, record_id.0, value.0),
            (space, record_id.1, value.1)
        )
    }
    fn immediate_store_open(&mut self) -> Self::Cond {
        paired!(self, immediate_store_open, (), ())
    }
    fn assumption(&mut self, watch: Self::Imm) -> Self::Cond {
        paired!(self, assumption, (watch.inner), (watch.bits))
    }
    fn not(&mut self, cond: Self::Cond) -> Self::Cond {
        paired!(self, not, cond)
    }
    fn any(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond {
        paired!(self, any, a, b)
    }
    fn all(&mut self, a: Self::Cond, b: Self::Cond) -> Self::Cond {
        paired!(self, all, a, b)
    }
    fn pick(&mut self, cond: Self::Cond, then: Self::Cond, otherwise: Self::Cond) -> Self::Cond {
        paired!(self, pick, cond, then, otherwise)
    }

    fn choose(
        &mut self,
        cond: Self::Cond,
        then: impl FnOnce(&mut Self) -> Self::Word,
        otherwise: impl FnOnce(&mut Self) -> Self::Word,
    ) -> Self::Word {
        self.choose_of(cond, then, otherwise)
    }
    fn effect_if(
        &mut self,
        cond: Self::Cond,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        self.effect_if_of(cond, then, cold)
    }
    fn effect_if_both(
        &mut self,
        first: Self::Cond,
        second: impl FnOnce(&mut Self) -> Self::Cond,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        self.effect_if_both_of(first, second, then, cold)
    }
    fn loop_words<const N: usize>(
        &mut self,
        init: [Self::Word; N],
        body: impl FnMut(&mut Self, [Self::Word; N]) -> (Self::Cond, [Self::Word; N]),
    ) -> [Self::Word; N] {
        self.loop_words_of(init, body)
    }
    fn guard(&mut self, cond: Self::Cond, miss: Self::Miss) -> Option<()> {
        self.guard_of(cond, miss)
    }
    fn guard_status(&mut self, cond: Self::Cond, miss: Self::Miss) -> Option<()> {
        self.guard_of(cond, miss)
    }
    fn known(&self, cond: Self::Cond) -> Option<bool> {
        cond.1.known().or_else(|| self.inner_ref().known(cond.0))
    }

    fn fill_window(
        &mut self,
        top: Self::Word,
        undefined: Self::Word,
        prefix: &[u64],
        passed: Passed<'_, Self::Word>,
        registers: u16,
    ) {
        let (passed_inner, passed_abstract) = split_passed(passed);
        paired!(
            self,
            fill_window,
            (top.0, undefined.0, prefix, passed_inner, registers),
            (top.1, undefined.1, prefix, passed_abstract, registers)
        );
    }
    fn find_span(
        &mut self,
        text: UnitSpan<Self::Word>,
        needle: UnitSpan<Self::Word>,
        from: Self::Word,
    ) -> (Self::Cond, Self::Word) {
        let (text_inner, text_abstract) = split_span(text);
        let (needle_inner, needle_abstract) = split_span(needle);
        let (cond, word) = self.inner().find_span(text_inner, needle_inner, from.0);
        let (cond_abstract, word_abstract) =
            self.abstract_op(|f| f.find_span(text_abstract, needle_abstract, from.1));
        ((cond, cond_abstract), (word, word_abstract))
    }
    fn rfind_span(
        &mut self,
        text: UnitSpan<Self::Word>,
        needle: UnitSpan<Self::Word>,
        from: Self::Word,
    ) -> (Self::Cond, Self::Word) {
        let (text_inner, text_abstract) = split_span(text);
        let (needle_inner, needle_abstract) = split_span(needle);
        let (cond, word) = self.inner().rfind_span(text_inner, needle_inner, from.0);
        let (cond_abstract, word_abstract) =
            self.abstract_op(|f| f.rfind_span(text_abstract, needle_abstract, from.1));
        ((cond, cond_abstract), (word, word_abstract))
    }
    fn span_equal_at(
        &mut self,
        text: UnitSpan<Self::Word>,
        needle: UnitSpan<Self::Word>,
        start: Self::Word,
    ) -> Self::Cond {
        let (text_inner, text_abstract) = split_span(text);
        let (needle_inner, needle_abstract) = split_span(needle);
        paired!(
            self,
            span_equal_at,
            (text_inner, needle_inner, start.0),
            (text_abstract, needle_abstract, start.1)
        )
    }
    fn copy_span(
        &mut self,
        wide: bool,
        target: Self::Word,
        source: Self::Word,
        length: Self::Word,
    ) {
        paired!(
            self,
            copy_span,
            (wide, target.0, source.0, length.0),
            (wide, target.1, source.1, length.1)
        );
    }
    fn fill_span(&mut self, wide: bool, target: Self::Word, unit: Self::Word, length: Self::Word) {
        paired!(
            self,
            fill_span,
            (wide, target.0, unit.0, length.0),
            (wide, target.1, unit.1, length.1)
        );
    }
    fn case_span(
        &mut self,
        target: Self::Word,
        source: Self::Word,
        length: Self::Word,
        upper: bool,
    ) {
        paired!(
            self,
            case_span,
            (target.0, source.0, length.0, upper),
            (target.1, source.1, length.1, upper)
        );
    }
    fn case_first_change_span(
        &mut self,
        source: Self::Word,
        length: Self::Word,
        upper: bool,
    ) -> Self::Word {
        paired!(
            self,
            case_first_change_span,
            (source.0, length.0, upper),
            (source.1, length.1, upper)
        )
    }
    fn walk_prototypes(
        &mut self,
        records: Self::Word,
        object: Self::Word,
        target: Self::Word,
        max_depth: u32,
    ) -> (Self::Cond, Self::Cond) {
        let (first, second) = self
            .inner()
            .walk_prototypes(records.0, object.0, target.0, max_depth);
        let (first_abstract, second_abstract) =
            self.abstract_op(|f| f.walk_prototypes(records.1, object.1, target.1, max_depth));
        ((first, first_abstract), (second, second_abstract))
    }
}
