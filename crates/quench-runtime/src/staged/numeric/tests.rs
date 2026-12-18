//! The staged Number operations on the concrete stage, against the interpreter's results.

use crate::Value;
use crate::bytecode::Operand;
use crate::staged::numeric::{
    ArithmeticOperation, BitwiseOperation, IncDecOperation, RelationOperation, RemainderOperation,
    UnaryOperation,
};
use crate::staged::*;
use crate::staged::test_frame::{Hooks, NumberProof, NumberWords, Numbers, TestFrame};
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

/// The word a Number holds in a register: its int32 word, or its binary64 bits.
fn word_of(number: NumberWord) -> u64 {
    match number {
        NumberWord::Int(value) => int_word(value),
        NumberWord::Float(value) => value.to_bits(),
    }
}

/// The representation a Number is held in, which its register's fact names.
fn domain_of(number: NumberWord) -> Domain {
    match number {
        NumberWord::Int(_) => Domain::Int32,
        NumberWord::Float(_) => Domain::Float64,
    }
}

/// A register's word as the Number it holds: the representation its fact names.
fn number_at(frame: &TestFrame<'_, Domain>, register: usize) -> NumberWord {
    let word = frame.registers[register];
    match frame.facts[register] {
        Domain::Int32 => NumberWord::Int(word as u32 as i32),
        Domain::Float64 => NumberWord::Float(f64::from_bits(word)),
    }
}

/// The int32 word of a Number register, read as its representation names: an int32 as it is, a
/// binary64 truncated.
fn int_word_of(fact: Domain, word: u64) -> u64 {
    match fact {
        Domain::Int32 => word as u32 as u64,
        Domain::Float64 => int_word(f64::from_bits(word) as i32),
    }
}

/// The binary64 word of a Number register, read as its representation names.
fn number_word_of(fact: Domain, word: u64) -> u64 {
    match fact {
        Domain::Int32 => f64::from(word as u32 as i32).to_bits(),
        Domain::Float64 => word,
    }
}

/// The word a write of `fact` keeps: an int32 word's low half, a binary64 word whole.
fn canonical_word(fact: Domain, word: u64) -> u64 {
    match fact {
        Domain::Int32 => word as u32 as u64,
        Domain::Float64 => word,
    }
}

/// The word and representation of a constant: an int32, or a binary64.
fn number_constant(value: Value) -> (u64, Domain) {
    match value.as_int() {
        Some(int) => (int_word(int), Domain::Int32),
        None => (
            value.as_number().expect("a Number constant").to_bits(),
            Domain::Float64,
        ),
    }
}

/// The frame of the Number rows: its Number registers keep the representation each was written
/// with, and every Number operand is proved (`prove_number`).
fn number_hooks() -> Hooks<Domain> {
    Hooks {
        fact: Domain::Int32,
        int_fact: Domain::Int32,
        number_fact: Domain::Float64,
        canonical: Some(canonical_word),
        constant_fact: Some(number_constant),
        numbers: Numbers::Words(NumberWords {
            int: int_word_of,
            number: number_word_of,
        }),
        prove: NumberProof::Always,
        ..Default::default()
    }
}

fn number_frame(left: NumberWord, right: NumberWord) -> TestFrame<'static, Domain> {
    let values = [left, right, NumberWord::Int(0)];
    let mut frame = TestFrame::with(values.map(word_of).to_vec(), number_hooks());
    for (fact, slot) in values.map(domain_of).into_iter().zip(frame.facts.iter_mut()) {
        *slot = fact;
    }
    frame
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
        Step::Value(_) => Some(number_at(&frame, 2)),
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
    match step_number_of::<{ op_kind::NUMBER }, _, _>(&mut stage, &mut frame, operation) {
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
        Step::Value(_) => Some(number_at(&frame, 2)),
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
        Step::Value(_) => Some(number_at(&frame, 2)),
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
        mode: ArithmeticMode::Canonical,
    }));
    match step(&mut stage, &mut frame, operation) {
        Step::Value(_) => Some(frame.values[2]),
        Step::Unresolved => None,
        Step::Control(_) => panic!("a unary operation transfers no control"),
    }
}
