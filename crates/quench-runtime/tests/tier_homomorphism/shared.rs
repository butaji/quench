// The rows, operand states, synthetic Concrete frame and ECMAScript references of the tier
// homomorphism tests (TOD-2177, S1.14). Two tests mount this file: the Concrete-against-reference
// test (`quench-runtime/tests/tier_homomorphism.rs`) and the Emit-against-Concrete test
// (`quench-runtime-engine/src/compiled/object_slots/emit/tier_homomorphism_tests.rs`, which reaches
// the crate-private `Emit`). Both crates mount it with `include!`, so it holds no inner attributes or
// inner doc comments. Design: `/mnt/project-files/v2-merged/s114/design.md`.

use quench_runtime::bytecode::{Operand, Register};
use quench_runtime::staged::{
    CallFrame, Concrete, Constant, Domain, Edge, ElementFrame, Float64, Frame, GlobalFrame, Int32,
    IntFact, NegativeZero, NoPlans, NumberFact, NumberOperation, NumericFrame, Operation, Overflow,
    PropertyFrame, Step, op_kind, step_of,
};
use quench_runtime::vm::operations::{NumberArithmetic, NumberBitwise, NumberRelation};
mod reference_semantics;
mod row_tables;
use reference_semantics::*;
use row_tables::*;

// ---------------------------------------------------------------------------------------------
// Rows: enumerated from the shared tables. Each consumer turns one table into a list.
// ---------------------------------------------------------------------------------------------

macro_rules! arithmetic_table {
    ($($operation:ident => $operator:ident, $method:ident, $instruction:ident, $symbol:tt, $float:ident, $checked:ident, $overflow:ident;)+) => {
        /// Each arithmetic row, and whether it has an int32 form (`Divide` has none: its checked
        /// form is `None` in the table, and no tier builds one).
        pub(crate) fn arithmetic_rows() -> Vec<(NumberArithmetic, bool)> {
            vec![$((NumberArithmetic::$operation, stringify!($checked) != "None")),+]
        }
    };
}
quench_runtime::number_arithmetic_rows!(arithmetic_table);

macro_rules! relation_table {
    ($($relation:ident => [$($operator:ident $symbol:literal),+ $(,)?], $stage_method:ident;)+) => {
        /// Each relation row.
        pub(crate) fn relation_rows() -> Vec<NumberRelation> { vec![$(NumberRelation::$relation),+] }
    };
}
quench_runtime::number_relation_rows!(relation_table);

macro_rules! bitwise_table {
    ($($operation:ident => $operator:ident, $stage_method:ident, $symbol:literal;)+) => {
        /// Each bitwise row.
        pub(crate) fn bitwise_rows() -> Vec<NumberBitwise> { vec![$(NumberBitwise::$operation),+] }
    };
}
quench_runtime::number_bitwise_rows!(bitwise_table);

// ---------------------------------------------------------------------------------------------
// Operand states and the synthetic frame the rows run on.
// ---------------------------------------------------------------------------------------------

/// A Number word a register holds, in the representation its frame fact names.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NumberWord {
    Int(i32),
    Float(f64),
}

impl NumberWord {
    /// The machine word a register of this word's representation holds: an int32's low 32 bits, or
    /// a binary64's bits.
    pub(crate) fn bits(self) -> u64 {
        match self {
            NumberWord::Int(value) => int_word(value),
            NumberWord::Float(value) => value.to_bits(),
        }
    }
    pub(crate) fn domain(self) -> Domain {
        match self {
            NumberWord::Int(_) => Domain::Int32,
            NumberWord::Float(_) => Domain::Float64,
        }
    }
}

/// A register frame over Number words. Its operand reads are the frame's own conversions: an int32
/// reads as itself, a binary64 as its bits, and each domain reads the other representation
/// converted (`i32 as f64` exactly, or the binary64 of an int). The synthetic frame's int32 read of a
/// binary64 truncates with `as`, not ToInt32, so int32 operands are generated as int32s only.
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
        self.values[usize::from(register)].bits()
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

impl GlobalFrame<Concrete> for NumberFrame {}
impl CallFrame<Concrete> for NumberFrame {}
impl PropertyFrame<Concrete> for NumberFrame {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }
}
impl ElementFrame<Concrete> for NumberFrame {}

impl NumericFrame<Concrete> for NumberFrame {
    fn int_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Int32<u64>> {
        let word =
            match self.values[usize::from(operand.register_index().expect("a register operand"))] {
                NumberWord::Int(value) => int_word(value),
                NumberWord::Float(value) => int_word(value as i32),
            };
        Some(Int32::by_fact(word, IntFact::int32_home()))
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete,
        operand: Operand,
        _miss: (),
    ) -> Option<Float64<u64>> {
        let word =
            match self.values[usize::from(operand.register_index().expect("a register operand"))] {
                NumberWord::Int(value) => f64::from(value).to_bits(),
                NumberWord::Float(value) => value.to_bits(),
            };
        Some(Float64::by_fact(word, NumberFact::float64_home()))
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

// ---------------------------------------------------------------------------------------------
// Independent references: the ECMAScript operations, written over i64 and f64.
// ---------------------------------------------------------------------------------------------

// The operand states, the seeded generator and the edge values are in `states.rs`.
include!("states.rs");
