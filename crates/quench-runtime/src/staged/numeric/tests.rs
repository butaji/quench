//! The staged Number operations on the concrete stage, against the interpreter's results.

use crate::bytecode::{Operand, Register};
use crate::staged::numeric::{
    ArithmeticOperation, BitwiseOperation, IncDecOperation, RelationOperation, RemainderOperation,
    UnaryOperation,
};
use crate::staged::*;
use crate::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation, NumberUnary};
mod float_and_relations;
mod int32_arithmetic;

/// A Number word a concrete frame holds in one of the two representations the staging
/// names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NumberWord {
    Int(i32),
    Float(f64),
}

fn int_word(value: i32) -> u64 {
    u64::from(value as u32)
}

/// A concrete frame whose registers hold Number words and whose write fact names their
/// representation, so staged arithmetic defines an int32 or a binary64 result.
struct NumberFrame {
    values: Vec<NumberWord>,
}

impl Frame<Concrete> for NumberFrame {
    type Fact = Domain;
    type Control = Edge;

    fn fact(&self, _register: Register) -> Domain {
        Domain::Int32
    }
    fn read(&mut self, _stage: &mut Concrete, register: Register) -> u64 {
        match self.values[usize::from(register)] {
            NumberWord::Int(value) => int_word(value),
            NumberWord::Float(value) => value.to_bits(),
        }
    }
    fn write(&mut self, _stage: &mut Concrete, register: Register, word: u64, fact: Domain) {
        self.values[usize::from(register)] = match fact {
            Domain::Int32 => NumberWord::Int(word as u32 as i32),
            Domain::Float64 => NumberWord::Float(f64::from_bits(word)),
        };
    }
    fn this(&mut self, _stage: &mut Concrete) -> u64 {
        unreachable!("Number operations read no this")
    }

    fn define_this(&mut self, _stage: &mut Concrete, _destination: Register, _this: u64) {
        unreachable!("Number operations read no this")
    }

    fn constant(&mut self, _stage: &mut Concrete, constant: Constant) -> (u64, Domain) {
        let value = constant.value;
        match value.as_int() {
            Some(int) => (int_word(int), Domain::Int32),
            None => (
                value.as_number().expect("a Number constant").to_bits(),
                Domain::Float64,
            ),
        }
    }
    fn truthiness(&mut self, _stage: &mut Concrete, _register: Register) -> Option<bool> {
        unreachable!("a Number operation decides no truthiness")
    }
    fn branch(&mut self, _stage: &mut Concrete, _condition: bool) -> Edge {
        unreachable!("a Number operation branches nowhere")
    }
    fn jump(&mut self, _stage: &mut Concrete) -> Edge {
        unreachable!("a Number operation jumps nowhere")
    }
    fn boolean(&mut self, _stage: &mut Concrete, _condition: bool) -> (u64, Domain) {
        unreachable!("a Number operation makes no boolean")
    }
}

impl crate::staged::GlobalFrame<Concrete> for NumberFrame {}

impl crate::staged::EnvironmentFrame<Concrete> for NumberFrame {}
impl crate::staged::HostStepFrame<Concrete> for NumberFrame {}

impl crate::staged::CallFrame<Concrete> for NumberFrame {}

impl crate::staged::PropertyFrame<Concrete> for NumberFrame {
    type Plans = crate::staged::NoPlans;

    fn plans(&self) -> crate::staged::NoPlans {
        crate::staged::NoPlans
    }
}

impl crate::staged::ElementFrame<Concrete> for NumberFrame {}

impl crate::staged::AllocationFrame<Concrete> for NumberFrame {}

impl ArithFrame<Concrete> for NumberFrame {
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        Some(crate::staged::Int32::by_fact(
            match self.values[usize::from(operand.register_index().expect("a register operand"))] {
                NumberWord::Int(value) => int_word(value),
                NumberWord::Float(value) => int_word(value as i32),
            },
            crate::staged::IntFact::int32_home(),
        ))
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        Some(crate::staged::Float64::by_fact(
            match self.values[usize::from(operand.register_index().expect("a register operand"))] {
                NumberWord::Int(value) => f64::from(value).to_bits(),
                NumberWord::Float(value) => value.to_bits(),
            },
            crate::staged::NumberFact::float64_home(),
        ))
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        Some(())
    }
    fn miss(&self) {}
    fn int_fact(&self) -> Domain {
        Domain::Int32
    }
    fn number_fact(&self) -> Domain {
        Domain::Float64
    }
}

impl NumericFrame<Concrete> for NumberFrame {}

fn number_frame(left: NumberWord, right: NumberWord) -> NumberFrame {
    NumberFrame {
        values: vec![left, right, NumberWord::Int(0)],
    }
}

/// The arithmetic result, or `None` where the operation left at its miss edge.
pub(crate) fn concrete_arithmetic(
    left: NumberWord,
    right: NumberWord,
    operation: NumberArithmetic,
    domain: Domain,
    overflow: Overflow,
) -> Option<NumberWord> {
    concrete_arithmetic_zero(
        left,
        right,
        operation,
        (domain, overflow),
        NegativeZero::Exit,
    )
}

/// `concrete_arithmetic` with `zero` for the product's negative zero.
fn concrete_arithmetic_zero(
    left: NumberWord,
    right: NumberWord,
    operation: NumberArithmetic,
    (domain, overflow): (Domain, Overflow),
    zero: NegativeZero,
) -> Option<NumberWord> {
    let mut stage = Concrete::new();
    let mut frame = number_frame(left, right);
    let operation = Operation::Number(NumberOperation::Arithmetic(ArithmeticOperation {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        operation,
        domain,
        overflow,
        zero,
        mode: ArithmeticMode::Canonical,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("arithmetic transfers no control"),
    }
}

pub(crate) fn concrete_relation(
    left: NumberWord,
    right: NumberWord,
    relation: NumberRelation,
    domain: Domain,
) -> bool {
    let mut stage = Concrete::new();
    let mut frame = number_frame(left, right);
    let operation = Operation::Number(NumberOperation::Relation(RelationOperation {
        left: Operand::register(0),
        right: Operand::register(1),
        relation,
        domain,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(word) => word != 0,
        _ => panic!("a relation produces a predicate"),
    }
}

/// `++`/`--` of an int32 register, or `None` where it left at its miss edge.
pub(crate) fn concrete_increment(
    value: i32,
    decrement: bool,
    overflow: Overflow,
) -> Option<NumberWord> {
    let mut stage = Concrete::new();
    let mut frame = number_frame(NumberWord::Int(value), NumberWord::Int(0));
    let operation = Operation::Number(NumberOperation::IncDec(IncDecOperation {
        destination: 2,
        source: 0,
        decrement,
        overflow,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("an increment transfers no control"),
    }
}

/// The remainder result, or `None` where the operation left at its miss edge.
fn concrete_remainder(left: NumberWord, right: NumberWord, domain: Domain) -> Option<NumberWord> {
    let mut stage = Concrete::new();
    let mut frame = number_frame(left, right);
    let operation = Operation::Number(NumberOperation::Remainder(RemainderOperation {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        domain,
        zero: NegativeZero::Exit,
        divisor_nonzero: false,
        mode: ArithmeticMode::Canonical,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a remainder transfers no control"),
    }
}

/// The bitwise result of an int32 pair, or `None` where the operation left at its miss edge.
pub(crate) fn concrete_bitwise(
    left: NumberWord,
    right: NumberWord,
    operation: NumberBitwise,
) -> Option<NumberWord> {
    let mut stage = Concrete::new();
    let mut frame = number_frame(left, right);
    let operation = Operation::Number(NumberOperation::Bitwise(BitwiseOperation {
        destination: 2,
        left: Operand::register(0),
        right: Operand::register(1),
        operation,
        mode: ArithmeticMode::Canonical,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a bitwise operation transfers no control"),
    }
}

/// The unary result of a Number in binary64, or `None` where the operation left at its miss edge.
pub(crate) fn concrete_unary(value: NumberWord, operation: NumberUnary) -> Option<NumberWord> {
    let mut stage = Concrete::new();
    let mut frame = number_frame(value, NumberWord::Int(0));
    let operation = Operation::Number(NumberOperation::Unary(UnaryOperation {
        destination: 2,
        source: Operand::register(0),
        operation,
        domain: Domain::Float64,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a unary operation transfers no control"),
    }
}
