//! `ArithFrame` and `NumericFrame` of the product: the operand reads pair each int32 and binary64
//! with the slot of the register it reads, where the inner frame holds it in that representation.

use crate::staged::ArenaStage;
use super::super::{Guided, GuidedCond, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, int_pair, number_pair, top, top_cond};
use crate::bytecode::{Operand, Register};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::compare::PointerWords;
use crate::staged::{
    ArithFrame, Frame, GeneralBinary, IntOf, NamedStore, NumberOf, NumberOperation, NumberProof,
    NumericFrame, NumericStage, NumericUpdate, Stage,
};
use crate::typed_ir::Type;

/// A numeric input carries its entry proof before the abstract stage is borrowed for conversion.
enum NumericInput {
    Int32(AbstractValue),
    Number(AbstractValue),
}

impl<F> GuidedFrame<'_, F> {
    fn numeric_input<S: Stage>(&self, operand: Operand) -> Option<NumericInput>
    where
        F: Frame<S>,
    {
        let register = operand.register_index()?;
        let ty = self.inner.register_type(register)?;
        // The lazy AOT slot provider can query the same facts cell as Guided::abstract_op.
        if ty.is_int32() {
            Some(NumericInput::Int32(self.slot_value(register)))
        } else if ty.is_subtype(Type::NUMBER) {
            Some(NumericInput::Number(self.slot_value(register)))
        } else {
            None
        }
    }
}

/// The inner stage's Number proof, paired with the abstract value of the register it proves.
pub struct GuidedNumber<N>(N, AbstractValue);

impl<S: Stage, N: NumberProof<S>> NumberProof<Guided<S>> for GuidedNumber<N> {
    #[inline(always)]
    fn word(self, stage: &mut Guided<S>) -> GuidedWord<S> {
        (self.0.word(stage.inner()), self.1)
    }
}

impl<S: Stage, F: ArithFrame<S>> ArithFrame<Guided<S>> for GuidedFrame<'_, F> {
    type Number = GuidedNumber<<F as ArithFrame<S>>::Number>;
    fn int_operand(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<IntOf<Guided<S>>> {
        let int = self.inner.int_operand(stage.inner(), operand, miss)?;
        Some(int_pair::<S>(int, self.operand_value(operand)))
    }
    fn number_operand(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<NumberOf<Guided<S>>> {
        let number = self.inner.number_operand(stage.inner(), operand, miss)?;
        let value = match self.numeric_input::<S>(operand) {
            Some(NumericInput::Int32(value)) => stage.abstract_op(|f| f.i32_to_f64(value)),
            Some(NumericInput::Number(value)) => value,
            None => AbstractValue::TOP,
        };
        Some(number_pair::<S>(number, value))
    }
    fn observe_operands(
        &mut self,
        stage: &mut Guided<S>,
        pair: [Operand; 2],
        fact: crate::staged::OperandObservation,
    ) {
        self.inner.observe_operands(stage.inner(), pair, fact)
    }
    fn held_int(&mut self, stage: &mut Guided<S>, operand: Operand) -> Option<IntOf<Guided<S>>> {
        let int = self.inner.held_int(stage.inner(), operand)?;
        Some(int_pair::<S>(int, self.operand_value(operand)))
    }
    fn constant_operand(&mut self, operand: Operand) -> Option<crate::Value> {
        self.inner.constant_operand(operand)
    }
    fn prove_number(
        &mut self,
        stage: &mut Guided<S>,
        register: Register,
        miss: S::Miss,
    ) -> Option<Self::Number> {
        let number = self.inner.prove_number(stage.inner(), register, miss)?;
        Some(GuidedNumber(number, self.slot_value(register)))
    }
    fn miss(&self) -> S::Miss {
        self.inner.miss()
    }
    fn operand_word(&mut self, stage: &mut Guided<S>, operand: Operand) -> Option<GuidedWord<S>> {
        let word = self.inner.operand_word(stage.inner(), operand)?;
        Some((word, self.operand_value(operand)))
    }
    fn int32_operand(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<IntOf<Guided<S>>> {
        let int = self.inner.int32_operand(stage.inner(), operand, miss)?;
        let value = match self.numeric_input::<S>(operand) {
            Some(NumericInput::Int32(value)) => value,
            Some(NumericInput::Number(value)) => stage
                .abstract_op(|f| f.to_int32(value, ()))
                .unwrap_or(AbstractValue::TOP),
            None => AbstractValue::TOP,
        };
        Some(int_pair::<S>(int, value))
    }
    fn stable_prototype(
        &mut self,
        stage: &mut Guided<S>,
        constructor: Register,
    ) -> Option<GuidedWord<S>> {
        self.inner
            .stable_prototype(stage.inner(), constructor)
            .map(top::<S>)
    }
    fn html_dda_possible(&self) -> bool {
        self.inner.html_dda_possible()
    }
    fn local_miss(&self) -> Option<S::Miss> {
        self.inner.local_miss()
    }
    fn int_result(&mut self, stage: &mut Guided<S>, word: GuidedWord<S>) -> GuidedWord<S> {
        top::<S>(self.inner.int_result(stage.inner(), inner::<S>(word)))
    }
    fn int_fact(&self) -> Self::Fact {
        self.inner.int_fact()
    }
    fn number_fact(&self) -> Self::Fact {
        self.inner.number_fact()
    }
    fn tagged_number_fact(&self) -> Option<Self::Fact> {
        self.inner.tagged_number_fact()
    }
    fn optional_int(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
    ) -> Option<(GuidedWord<S>, Option<GuidedCond<S>>)> {
        let (word, cond) = self.inner.optional_int(stage.inner(), operand)?;
        Some((top::<S>(word), cond.map(top_cond::<S>)))
    }
    fn store_numeric_local(
        &mut self,
        stage: &mut Guided<S>,
        local: Register,
        word: GuidedWord<S>,
        fact: Self::Fact,
    ) -> bool {
        self.inner
            .store_numeric_local(stage.inner(), local, word.0, fact)
    }
    fn general_operators(&self) -> bool {
        self.inner.general_operators()
    }
    fn general_unary(
        &mut self,
        stage: &mut Guided<S>,
        operator: u32,
        source: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.general_unary(stage.inner(), operator, source)?;
        Some((top::<S>(word), fact))
    }
    fn general_binary(
        &mut self,
        stage: &mut Guided<S>,
        binary: GeneralBinary,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.general_binary(stage.inner(), binary)?;
        Some((top::<S>(word), fact))
    }
    fn general_decision(
        &mut self,
        stage: &mut Guided<S>,
        binary: GeneralBinary,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.general_decision(stage.inner(), binary)?;
        Some((top::<S>(word), fact))
    }
    fn general_update(
        &mut self,
        stage: &mut Guided<S>,
        update: NumericUpdate,
        source: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let (word, fact) = self.inner.general_update(stage.inner(), update, source)?;
        Some((top::<S>(word), fact))
    }
    #[cfg(not(stencil_build))]
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        self.inner.number_by_facts(decoded)
    }
    #[cfg(not(stencil_build))]
    fn static_operands(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
    ) -> Option<crate::staged::compare::PairFact> {
        self.inner.static_operands(stage.inner(), operands)
    }
    #[cfg(not(stencil_build))]
    fn pointer_words(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
    ) -> Option<PointerWords<GuidedWord<S>>> {
        Some(match self.inner.pointer_words(stage.inner(), operands)? {
            PointerWords::Words { words, nullish } => PointerWords::Words {
                words: words.map(top::<S>),
                nullish,
            },
            PointerWords::Sentinel { number, maybe, missing } => PointerWords::Sentinel {
                number: top::<S>(number),
                maybe,
                missing: top::<S>(missing),
            },
        })
    }
    #[cfg(not(stencil_build))]
    fn text_contents_equal(
        &mut self,
        stage: &mut Guided<S>,
        words: [GuidedWord<S>; 2],
    ) -> Option<GuidedCond<S>> {
        let words = words.map(inner::<S>);
        self.inner
            .text_contents_equal(stage.inner(), words)
            .map(top_cond::<S>)
    }
    #[cfg(not(stencil_build))]
    fn absent_words(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
    ) -> Option<([GuidedWord<S>; 2], bool)> {
        let (words, maybe) = self.inner.absent_words(stage.inner(), operands)?;
        Some((words.map(top::<S>), maybe))
    }
    #[cfg(not(stencil_build))]
    fn absent_equal(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
        strict: bool,
    ) -> Option<GuidedCond<S>> {
        self.inner
            .absent_equal(stage.inner(), operands, strict)
            .map(top_cond::<S>)
    }
    #[cfg(not(stencil_build))]
    fn identity_typed(&mut self, stage: &mut Guided<S>, operands: [Operand; 2]) -> bool {
        self.inner.identity_typed(stage.inner(), operands)
    }
}

impl<S: ArenaStage, F: NumericFrame<S>> NumericFrame<Guided<S>> for GuidedFrame<'_, F> {
    const STEP_SHARD: u8 = <F as NumericFrame<S>>::STEP_SHARD;

    fn field_load(
        &mut self,
        stage: &mut Guided<S>,
        lookup: crate::bytecode::FieldLookup,
        destination: Register,
    ) -> Option<(GuidedWord<S>, Self::Fact)> {
        let found = self.inner.field_load(stage.inner(), lookup, destination);
        self.define_slot(destination);
        let (word, fact) = found?;
        Some((top::<S>(word), fact))
    }
    fn field_store(&mut self, stage: &mut Guided<S>, store: NamedStore) -> Option<GuidedWord<S>> {
        self.inner.field_store(stage.inner(), store).map(top::<S>)
    }
}
