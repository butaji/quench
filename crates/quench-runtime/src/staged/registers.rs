//! A staged register window. The input type supplies its only external reads.
use super::*;
use quench_facts::fact_edge::{EdgeEvent, FactEdge};
use crate::Value;
use crate::bytecode::Operand;
/// The fact the interpreter keeps about a register: how its word becomes a `Value`. A staged
/// numeric row defines a binary64 result as its raw bits, which the write boxes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InterpreterFact {
    Value,
    Double,
}

impl InterpreterFact {
    #[inline]
    pub(crate) fn tag(self, word: u64) -> Value {
        match self {
            Self::Value => Value::from_bits(word),
            Self::Double => Value::number(f64::from_bits(word)),
        }
    }
}

pub(super) trait Inputs<S: NumericStage> {
    type Control;
    fn constant(&self, _: Operand) -> Option<Value> {
        None
    }
    fn pair(&self, _: [Operand; 2]) -> Option<compare::PairFact> {
        None
    }
    fn truth(&self, stage: &mut S, word: S::Word) -> Option<S::Cond>;
    fn observe(&mut self, _: &mut S, _: S::Word) {}
    fn miss(&self) -> S::Miss;
    fn edge(&self, condition: Option<S::Cond>) -> Self::Control;
}
pub(super) struct Registers<I, W = u64> {
    pub(super) registers: Vec<W>,
    pub(super) inputs: I,
}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> Frame<S> for Registers<I, S::Word> {
    type Fact = InterpreterFact;
    type Control = I::Control;

    fn fact(&self, _register: Register) -> Self::Fact {
        InterpreterFact::Value
    }

    fn read(&mut self, stage: &mut S, register: Register) -> S::Word {
        let word = self.registers[register.index()];
        self.inputs.observe(stage, word);
        word
    }

    fn write(&mut self, stage: &mut S, register: Register, value: S::Word, fact: Self::Fact) {
        self.registers[register.index()] = match fact {
            InterpreterFact::Value => value,
            InterpreterFact::Double => stage.box_number(Float64::of_row(value)),
        };
    }

    /// A register window holds no `this`.
    fn this(&mut self, stage: &mut S) -> S::Word {
        stage.constant(Value::DELETED.to_bits())
    }

    fn define_this(&mut self, _stage: &mut S, destination: Register, this: S::Word) {
        self.registers[destination.index()] = this;
    }

    fn constant(&mut self, stage: &mut S, constant: Constant) -> (S::Word, Self::Fact) {
        (
            stage.constant(constant.value.to_bits()),
            InterpreterFact::Value,
        )
    }

    fn truthiness(&mut self, stage: &mut S, register: Register) -> Option<S::Cond> {
        let word = self.read(stage, register);
        self.inputs.truth(stage, word)
    }
    fn branch(&mut self, _: &mut S, condition: S::Cond) -> Self::Control {
        self.inputs.edge(Some(condition))
    }
    fn jump(&mut self, _: &mut S) -> Self::Control {
        self.inputs.edge(None)
    }
    fn boolean(&mut self, stage: &mut S, condition: S::Cond) -> (S::Word, Self::Fact) {
        let yes = stage.constant(Value::TRUE.to_bits());
        let no = stage.constant(Value::FALSE.to_bits());
        (stage.select(condition, yes, no), InterpreterFact::Value)
    }
}
impl<S: NumericStage + ArenaStage, I: Inputs<S>> GlobalFrame<S> for Registers<I, S::Word> {}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> EnvironmentFrame<S> for Registers<I, S::Word> {}
impl<S: NumericStage + ArenaStage, I: Inputs<S>> crate::staged::HostStepFrame<S> for Registers<I, S::Word> {}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> crate::staged::CallFrame<S> for Registers<I, S::Word> {}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> PropertyFrame<S> for Registers<I, S::Word> {
    type Plans = NoPlans;

    fn plans(&self) -> NoPlans {
        NoPlans
    }
}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> ElementFrame<S> for Registers<I, S::Word> {}

impl<S: NumericStage + ArenaStage, I: Inputs<S>> ArithFrame<S> for Registers<I, S::Word> {
    type Number = Proven<S::Word>;
    fn static_operands(&mut self, _: &mut S, operands: [Operand; 2]) -> Option<compare::PairFact> {
        self.inputs.pair(operands)
    }
    fn operand_word(&mut self, stage: &mut S, operand: Operand) -> Option<S::Word> {
        match operand.register_index() {
            Some(register) => Some(self.read(stage, register)),
            None => Some(stage.constant(self.constant_operand(operand)?.to_bits())),
        }
    }
    fn constant_operand(&mut self, operand: Operand) -> Option<Value> {
        self.inputs.constant(operand)
    }
    fn int_operand(
        &mut self,
        stage: &mut S,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<Int32<S::Word>> {
        let word = self.operand_word(stage, operand)?;
        Int32::guard(stage, word, miss, &FactEdge::at(EdgeEvent::Miss))
    }
    fn number_operand(
        &mut self,
        stage: &mut S,
        operand: Operand,
        miss: S::Miss,
    ) -> Option<Float64<S::Word>> {
        let word = self.operand_word(stage, operand)?;
        Float64::guard(stage, word, miss, &FactEdge::at(EdgeEvent::Miss))
    }
    fn int_result(&mut self, stage: &mut S, word: S::Word) -> S::Word {
        let payload = stage.uextend32(word);
        value::int_word(stage, payload)
    }
    fn tagged_number_fact(&self) -> Option<Self::Fact> {
        Some(InterpreterFact::Value)
    }
    fn int_fact(&self) -> Self::Fact {
        InterpreterFact::Value
    }
    fn number_fact(&self) -> Self::Fact {
        InterpreterFact::Double
    }
    fn prove_number(&mut self, stage: &mut S, register: Register, miss: S::Miss) -> Option<Self::Number> {
        let word = self.read(stage, register);
        Float64::guard(stage, word, miss, &FactEdge::at(EdgeEvent::Miss))?;
        Some(Proven::of(word))
    }
    fn miss(&self) -> S::Miss {
        self.inputs.miss()
    }
}
impl<S: NumericStage + ArenaStage, I: Inputs<S>> NumericFrame<S> for Registers<I, S::Word> where
    Self: AllocationFrame<S>
{
}
