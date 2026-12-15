//! The comparison jumps on the interpreter's stage (`Concrete`).
use super::*;
use crate::ValueType;
use crate::bytecode::{Op, Register};
use crate::staged::tests::ConcreteFrame;
use crate::staged::{
    Arenas, ArithFrame, Concrete, Constant, Edge, EnvironmentFrame, Frame, GlobalFrame, NoPlans,
    NumericFrame, OperandObservation, PropertyFrame, Stage,
};
use crate::typed_ir::Type;
use oxc_ast::ast::BinaryOperator;
mod nullish_and_equality;
mod relation_jumps;

/// A register file that records the decisions it is asked for, answering them with `answer`, and
/// the facts a jump proves along its edges; `types` are the registers' proved types.
struct Probe {
    registers: Vec<u64>,
    calls: Vec<GeneralBinary>,
    observations: Vec<OperandObservation>,
    general: bool,
    answer: Option<bool>,
    types: Vec<Option<Type>>,
    refined: Vec<(Register, Type, Edge)>,
    html_dda: bool,
    /// The object record table the frame walks prototypes in, and the constructor `prototype` link
    /// it holds as a Stable fact.
    prototype: Option<u64>,
}

impl Probe {
    fn of(values: &[Value]) -> Self {
        Self {
            registers: values.iter().map(|value| value.to_bits()).collect(),
            calls: Vec::new(),
            observations: Vec::new(),
            general: false,
            answer: None,
            types: Vec::new(),
            refined: Vec::new(),
            html_dda: true,
            prototype: None,
        }
    }
}

impl Frame<Concrete<Arenas>> for Probe {
    type Fact = ();
    type Control = Edge;
    fn fact(&self, _register: Register) {}
    fn register_type(&self, register: Register) -> Option<Type> {
        self.types.get(register.index()).copied().flatten()
    }
    fn refine(&mut self, register: Register, ty: Type, edge: Edge) {
        self.refined.push((register, ty, edge));
    }
    fn read(&mut self, _stage: &mut Concrete<Arenas>, register: Register) -> u64 {
        self.registers[register.index()]
    }
    fn write(&mut self, _stage: &mut Concrete<Arenas>, register: Register, value: u64, _fact: ()) {
        self.registers[register.index()] = value;
    }
    fn this(&mut self, _stage: &mut Concrete<Arenas>) -> u64 {
        Value::DELETED.to_bits()
    }
    fn define_this(&mut self, _stage: &mut Concrete<Arenas>, destination: Register, this: u64) {
        self.registers[destination.index()] = this;
    }
    fn constant(&mut self, _stage: &mut Concrete<Arenas>, constant: Constant) -> (u64, ()) {
        (constant.value.to_bits(), ())
    }
    fn truthiness(&mut self, _stage: &mut Concrete<Arenas>, _register: Register) -> Option<bool> {
        None
    }
    fn branch(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> Edge {
        if condition {
            Edge::Target
        } else {
            Edge::Following
        }
    }
    fn jump(&mut self, _stage: &mut Concrete<Arenas>) -> Edge {
        Edge::Target
    }
    fn boolean(&mut self, _stage: &mut Concrete<Arenas>, condition: bool) -> (u64, ()) {
        (Value::boolean(condition).to_bits(), ())
    }

}

impl crate::staged::HostStepFrame<Concrete<Arenas>> for Probe {}

impl GlobalFrame<Concrete<Arenas>> for Probe {}

impl EnvironmentFrame<Concrete<Arenas>> for Probe {}

impl crate::staged::CallFrame<Concrete<Arenas>> for Probe {}
impl crate::staged::ElementFrame<Concrete<Arenas>> for Probe {}
impl PropertyFrame<Concrete<Arenas>> for Probe {
    type Plans = NoPlans;
    fn plans(&self) -> NoPlans {
        NoPlans
    }

}

impl crate::staged::AllocationFrame<Concrete<Arenas>> for Probe {}

impl ArithFrame<Concrete<Arenas>> for Probe {
    fn general_decision(&mut self, _stage: &mut Concrete<Arenas>, binary: GeneralBinary) -> Option<(u64, ())> {
        self.calls.push(binary);
        self.answer
            .map(|holds| (Value::boolean(holds).to_bits(), ()))
    }
    fn int_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        unreachable!("no int operand")
    }
    fn int32_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Int32<u64>> {
        let number =
            Value::from_bits(self.registers[usize::from(operand.register_index()?)]).as_number()?;
        Some(crate::staged::Int32::by_fact(
            u64::from(crate::value::number_to_u32(number)),
            crate::staged::IntFact::int32_home(),
        ))
    }
    fn number_operand(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        operand: Operand,
        _miss: (),
    ) -> Option<crate::staged::Float64<u64>> {
        use crate::staged::{EdgeEvent, FactEdge, Float64};
        let value = Value::from_bits(self.registers[usize::from(operand.register_index()?)]);
        Float64::checked(value, &FactEdge::at(EdgeEvent::Miss))
    }
    fn tagged_number_fact(&self) -> Option<()> {
        Some(())
    }
    fn general_operators(&self) -> bool {
        self.general
    }
    fn observe_operands(&mut self, _: &mut Concrete<Arenas>, pair: [Operand; 2], fact: OperandObservation) {
        assert_eq!(pair, [Operand::register(0), Operand::register(1)]);
        self.observations.push(fact);
    }
    fn prove_number(
        &mut self,
        _stage: &mut Concrete<Arenas>,
        _register: Register,
        _miss: (),
    ) -> Option<()> {
        None
    }
    fn miss(&self) {}
    fn html_dda_possible(&self) -> bool {
        self.html_dda
    }
    fn stable_prototype(&mut self, _stage: &mut Concrete<Arenas>, _constructor: Register) -> Option<u64> {
        self.prototype
    }
    fn int_fact(&self) {}
    fn number_fact(&self) {}
}

impl NumericFrame<Concrete<Arenas>> for Probe {}

/// The step of the comparison jump of registers 0 and 1 over `frame`.
fn run(frame: &mut Probe, comparison: Comparison, negate: bool) -> Step<u64, Edge> {
    let operation = Operation::CompareJump {
        comparison,
        left: Operand::register(0),
        right: Operand::register(1),
        negate,
    };
    crate::staged::step(&mut Concrete::reading(heap), frame, operation)
}

/// The edge a comparison jump of registers 0 and 1 takes on the interpreter's stage.
fn edge(comparison: Comparison, [left, right]: [Value; 2], negate: bool) -> Edge {
    let mut stage = Concrete::new();
    let mut frame = ConcreteFrame {
        registers: vec![left.to_bits(), right.to_bits()],
        inputs: None,
    };
    let operation = Operation::CompareJump {
        comparison,
        left: Operand::register(0),
        right: Operand::register(1),
        negate,
    };
    match crate::staged::step(&mut stage, &mut frame, operation) {
        Step::Control(edge) => edge,
        _ => panic!("a relation of Numbers jumps one way or the other"),
    }
}

/// The relation by the language's own operators over binary64, independent of the staged one.
fn probe(relation: NumberRelation, left: f64, right: f64) -> bool {
    match relation {
        NumberRelation::Equal => left == right,
        NumberRelation::NotEqual => left != right,
        NumberRelation::LessThan => left < right,
        NumberRelation::LessEqual => left <= right,
        NumberRelation::GreaterThan => left > right,
        NumberRelation::GreaterEqual => left >= right,
    }
}

const RELATIONS: [NumberRelation; 6] = [
    NumberRelation::Equal,
    NumberRelation::NotEqual,
    NumberRelation::LessThan,
    NumberRelation::LessEqual,
    NumberRelation::GreaterThan,
    NumberRelation::GreaterEqual,
];

/// `JumpBinaryFalse` decodes to a jump on the failing comparison: an equality to its strictness
/// and negation, a relational operator to its relation, any other operator to itself.
/// The operation `operator`'s `JumpBinaryFalse` (over registers 1 and 2, jumping to 9) decodes to.
fn decode_comparison_jump(operator: BinaryOperator) -> Option<Operation<u64, ()>> {
    let (left, right) = (Operand::register(1).0, Operand::register(2).0);
    let instruction = WideInstruction::new(Op::JumpBinaryFalse, operator as u16, left, right, 9);
    Operation::<u64, ()>::decode(instruction, crate::staged::DecodeContext::EMPTY)
}

#[test]
fn jump_binary_false_decodes_to_a_jump_where_the_comparison_fails() {
    let Some(jump) =
        decode_comparison_jump(BinaryOperator::LessThan).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    let (comparison, left, right, negate) = (jump.comparison, jump.left, jump.right, jump.negate);
    assert_eq!(
        comparison,
        Comparison::Relation {
            relation: NumberRelation::LessThan,
            domain: Domain::Float64
        }
    );
    assert_eq!(
        (left.register_index(), right.register_index(), negate),
        (Some(1), Some(2), true)
    );
    equality_operators_decode_to_equality_comparisons();
    instanceof_and_in_decode_to_the_vm_comparisons();
}

fn equality_operators_decode_to_equality_comparisons() {
    for (operator, strict, negated) in [
        (BinaryOperator::Equality, false, false),
        (BinaryOperator::Inequality, false, true),
        (BinaryOperator::StrictEquality, true, false),
        (BinaryOperator::StrictInequality, true, true),
    ] {
        let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) = decode_comparison_jump(operator).and_then(Operation::as_compare_jump)
        else {
            panic!("a comparison jump decodes")
        };
        assert_eq!(comparison, Comparison::Equality { strict, negated });
        assert_eq!(
            comparison.operator(),
            Some(operator as u32),
            "the VM decides it by its own operator"
        );
    }
}

fn instanceof_and_in_decode_to_the_vm_comparisons() {
    let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
        decode_comparison_jump(BinaryOperator::Instanceof).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    assert_eq!(
        (comparison, comparison.operator()),
        (
            Comparison::Instanceof,
            Some(BinaryOperator::Instanceof as u32)
        )
    );
    let Some(crate::staged::op_kind::kind_types::CompareJumpFields { comparison, .. }) =
        decode_comparison_jump(BinaryOperator::In).and_then(Operation::as_compare_jump)
    else {
        panic!("a comparison jump decodes")
    };
    assert_eq!(comparison, Comparison::Operator(BinaryOperator::In as u32));
}

/// Whether the language's equality holds of `left` and `right`, for a pair their words decide;
/// `None` for any other pair.
fn equality_the_words_decide(left: Value, right: Value, strict: bool) -> Option<bool> {
    let nullish_pair = !strict
        && [left, right]
            .iter()
            .all(|value| value.is_null() || value.is_undefined());
    let same = left == right && left.as_number().is_none_or(|number| !number.is_nan());
    let decided =
        left == right || (left.as_int().is_some() && right.as_int().is_some()) || nullish_pair;
    decided.then_some(same || nullish_pair)
}

/// The nullish test of register 0 against `expected` (`Operand` 1 is its constant side).
fn nullish_test(expected: ValueType, strict: bool, negated: bool) -> Comparison {
    Comparison::Nullish {
        expected,
        strict,
        negated,
    }
}

/// The int32 bits the language's own operators make of two int32 values, independent of the staged ones.
fn bits(operation: NumberBitwise, left: i32, right: i32) -> i32 {
    let count = right as u32 & 31;
    match operation {
        NumberBitwise::And => left & right,
        NumberBitwise::Or => left | right,
        NumberBitwise::Xor => left ^ right,
        NumberBitwise::ShiftLeft => left.wrapping_shl(count),
        NumberBitwise::ShiftRight => left >> count,
        NumberBitwise::ShiftRightUnsigned => ((left as u32) >> count) as i32,
    }
}

mod walk;

/// The VM's decision of `operator` over the registers 0 and 1, as a jump asks for it.
fn registers_decision(operator: u32) -> GeneralBinary {
    GeneralBinary {
        operator,
        left: Operand::register(0),
        right: Operand::register(1),
    }
}

#[test]
fn comparison_domains_are_symmetric_and_preserve_absence() {
    use super::Held::{Byte, Float64, Int32, MaybeNumber, Optional, Other, Word};
    let all = [Int32, Float64, Optional, MaybeNumber, Word, Byte, Other];
    for left in all {
        for right in all {
            for flag in [false, true] {
                assert_eq!(pair_fact(left, right, flag), pair_fact(right, left, flag));
            }
        }
    }
    for optional in [Optional, MaybeNumber] {
        for numeric in [Int32, Float64] {
            assert_eq!(pair_fact(optional, numeric, false), Some(PairFact::Number(Domain::Float64)));
            assert_eq!(pair_fact(optional, numeric, true), Some(PairFact::Absent));
        }
        for other in [Optional, MaybeNumber] {
            assert_eq!(pair_fact(optional, other, false), Some(PairFact::Absent));
        }
        for unrelated in [Byte, Word, Other] {
            assert_eq!(pair_fact(optional, unrelated, true), None);
        }
    }
}
