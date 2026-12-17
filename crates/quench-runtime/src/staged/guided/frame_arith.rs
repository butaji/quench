//! `ArithFrame` and `NumericFrame` of the product: the operand reads pair each int32 and binary64
//! with the slot of the register it reads, where the inner frame holds it in that representation.

use crate::staged::ArenaStage;
use super::super::{Guided, GuidedCond, GuidedWord};
use super::GuidedFrame;
use super::words::{inner, int_pair, number_pair, top, top_cond};
use crate::bytecode::{Operand, Register};
use crate::staged::abstract_stage::AbstractValue;
use crate::staged::{
    ArithFrame, GeneralBinary, IntOf, NamedStore, NumberOf, NumberOperation, NumberProof,
    NumericFrame, NumericStage, NumericUpdate, Stage,
};
use crate::typed_ir::Type;

/// A numeric input carries its entry proof before the abstract stage is borrowed for conversion.
enum NumericInput {
    Int32(AbstractValue),
    Number(AbstractValue),
}

impl<F> GuidedFrame<'_, F> {
    fn immediate<S: Stage>(&mut self, operand: Operand) -> Option<(AbstractValue, Type)>
    where
        F: ArithFrame<S>,
    {
        let value = self.inner.constant_operand(operand)?;
        Some(super::constant_word(super::Constant::untyped(value)))
    }

    fn numeric_input<S: Stage>(&mut self, operand: Operand) -> Option<NumericInput>
    where
        F: ArithFrame<S>,
    {
        // Recover a pooled immediate through the same decoder as the
        // abstract frame. A register instead carries its entry proof.
        let (value, ty) = if let Some(register) = operand.register_index() {
            let ty = self.inner.register_type(register)?;
            (self.slot_value(register), ty)
        } else {
            self.immediate::<S>(operand)?
        };
        if ty.is_int32() {
            Some(NumericInput::Int32(value))
        } else if ty.is_subtype(Type::NUMBER) {
            Some(NumericInput::Number(value))
        } else {
            None
        }
    }

    fn integer_value<S: Stage>(&mut self, operand: Operand) -> AbstractValue
    where
        F: ArithFrame<S>,
    {
        if let Some(register) = operand.register_index() {
            return self.slot_value(register);
        }
        match self.numeric_input::<S>(operand) {
            Some(NumericInput::Int32(value)) => value,
            _ => AbstractValue::TOP,
        }
    }
}

/// The inner stage's Number proof, paired with the abstract value of the register it proves.
pub struct GuidedNumber<N>(N, AbstractValue);

impl<S: Stage, N: NumberProof<S>> NumberProof<Guided<S>> for GuidedNumber<N> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn word(self, stage: &mut Guided<S>) -> GuidedWord<S> {
        (self.0.word(stage.inner()), self.1)
    }
}

impl<S: Stage, F: ArithFrame<S>> ArithFrame<Guided<S>> for GuidedFrame<'_, F> {
    type Number = GuidedNumber<<F as ArithFrame<S>>::Number>;

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn observe_operands(
                &mut self,
                @stage stage: &mut Guided<S>,
                pair: [Operand; 2],
                fact: crate::staged::OperandObservation,
            ) => pass;
            fn constant_operand(&mut self, operand: Operand) -> Option<crate::Value> => pass;
            fn stable_prototype(
                &mut self,
                @stage stage: &mut Guided<S>,
                constructor: Register,
            ) -> Option<GuidedWord<S>> => opt_word;
            fn store_numeric_local(
                &mut self,
                @stage stage: &mut Guided<S>,
                local: Register,
                @word word: GuidedWord<S>,
                fact: Self::Fact,
            ) -> bool => pass;
            fn general_unary(
                &mut self,
                @stage stage: &mut Guided<S>,
                operator: u32,
                source: Register,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn general_binary(
                &mut self,
                @stage stage: &mut Guided<S>,
                binary: GeneralBinary,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn general_decision(
                &mut self,
                @stage stage: &mut Guided<S>,
                binary: GeneralBinary,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            fn general_update(
                &mut self,
                @stage stage: &mut Guided<S>,
                update: NumericUpdate,
                source: Register,
            ) -> Option<(GuidedWord<S>, Self::Fact)> => opt_pair;
            #[cfg(not(stencil_build))]
            fn static_operands(
                &mut self,
                @stage stage: &mut Guided<S>,
                operands: [Operand; 2],
            ) -> Option<crate::staged::compare::PairFact> => pass;
            #[cfg(not(stencil_build))]
            fn absent_equal(
                &mut self,
                @stage stage: &mut Guided<S>,
                operands: [Operand; 2],
                strict: bool,
            ) -> Option<GuidedCond<S>> => opt_cond;
            #[cfg(not(stencil_build))]
            fn identity_typed(&mut self, @stage stage: &mut Guided<S>, operands: [Operand; 2]) -> bool => pass;
        }
        shared {
            fn miss(&self) -> S::Miss => pass;
            fn html_dda_possible(&self) -> bool => pass;
            fn local_miss(&self) -> Option<S::Miss> => pass;
            fn boxes_ints(&self) -> bool => pass;
            fn int_fact(&self) -> Self::Fact => pass;
            fn number_fact(&self) -> Self::Fact => pass;
            fn tagged_number_fact(&self) -> Option<Self::Fact> => pass;
            fn general_operators(&self) -> bool => pass;
        }
    }

    // A register can have several homes over its lifetime. Its fitted slots
    // here can still prove exact arithmetic for this particular use.
    #[cfg(not(stencil_build))]
    fn guest_float(&self, register: Register) -> bool {
        self.slot(register).guest_float()
    }

    #[cfg(not(stencil_build))]
    fn integer_input(&mut self, operand: Operand) -> Option<crate::typed_ir::IntRange> {
        let ty = match operand.register_index() {
            Some(reg) => self.slot(reg).ty,
            None => self.immediate::<S>(operand)?.1,
        };
        ty.int_range()
    }

    #[cfg(not(stencil_build))]
    fn number_by_facts(&self, decoded: NumberOperation) -> NumberOperation {
        self.inner.number_by_facts(decoded)
    }

    fn int_operand(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<IntOf<Guided<S>>> {
        let int = self.inner.int_operand(stage.inner(), operand, miss)?;
        Some(int_pair::<S>(int, self.integer_value::<S>(operand)))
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
    fn held_int(&mut self, stage: &mut Guided<S>, operand: Operand) -> Option<IntOf<Guided<S>>> {
        let int = self.inner.held_int(stage.inner(), operand)?;
        Some(int_pair::<S>(int, self.integer_value::<S>(operand)))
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
    fn optional_int(
        &mut self,
        stage: &mut Guided<S>,
        operand: Operand,
    ) -> Option<(GuidedWord<S>, Option<GuidedCond<S>>)> {
        let (word, cond) = self.inner.optional_int(stage.inner(), operand)?;
        Some((top::<S>(word), cond.map(top_cond::<S>)))
    }

    #[cfg(not(stencil_build))]
    fn pointer_words(
        &mut self,
        stage: &mut Guided<S>,
        operands: [Operand; 2],
    ) -> Option<crate::staged::compare::PointerWords<GuidedWord<S>>> {
        use crate::staged::compare::PointerWords;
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
        self.inner
            .text_contents_equal(stage.inner(), words.map(inner::<S>))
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
}

impl<S: ArenaStage, F: NumericFrame<S>> NumericFrame<Guided<S>> for GuidedFrame<'_, F> {
    const STEP_SHARD: u8 = <F as NumericFrame<S>>::STEP_SHARD;

    forward_stage! {
        to self.inner;
        via Guided::<S>::inner;
        lower inner::<S>, super::words::inner_cond::<S>;
        lift top::<S>, top_cond::<S>;
        mut {
            fn field_store(
                &mut self,
                @stage stage: &mut Guided<S>,
                store: NamedStore,
            ) -> Option<GuidedWord<S>> => opt_word;
        }
        shared {}
    }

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
}
