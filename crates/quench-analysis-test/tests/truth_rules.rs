//! Branch facts from the same rows that the closed projection specializes.
use quench_runtime::ValueType;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::{Abstract, AbstractValue};
use quench_runtime::staged::{self, Edge, Operation, TruthRule};
use quench_runtime::typed_ir::{IntRange, Lattice, Type};

type Row = Operation<AbstractValue, ()>;
const R0: Register = Register::from_raw(0);
const R1: Register = Register::from_raw(1);
const R2: Register = Register::from_raw(2);

fn jump(truth: TruthRule, taken: bool) -> Row {
    Row::JumpIf {
        register: R0,
        taken,
        truth,
    }
}

fn branch(slot: Slot, truth: TruthRule, taken: bool) -> AbstractFrame {
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    frame.slots.fill(slot);
    let _ = staged::step(&mut Abstract::default(), &mut frame, jump(truth, taken));
    frame
}

#[test]
fn zero_folds_in_opposite_directions_under_the_two_truth_rules() {
    let zero = Slot::of_ints(IntRange::singleton(0));
    let lua = TruthRule::NullishOrFalse;
    let js = TruthRule::Coercive;
    for (rule, taken) in [(lua, true), (js, false)] {
        let frame = branch(zero, rule, taken);
        assert!(matches!(
            jump(rule, taken).specialized(frame.effect),
            Row::Jump
        ));
        let frame = branch(zero, rule, !taken);
        assert!(matches!(
            jump(rule, !taken).specialized(frame.effect),
            Row::Nop
        ));
    }
}

#[test]
fn presence_edges_partition_numbers_and_object_links_without_losing_absence() {
    for value in [Type::NUMBER, Type::DIRECT_OBJECT_FAMILY] {
        for missing in [Type::UNDEFINED, Type::language(ValueType::Null), Type::NULLISH] {
            let slot = Slot::of_type(value.join(missing));
            for taken in [true, false] {
                let frame = branch(slot, TruthRule::NullishOrFalse, taken);
                assert!(frame.effect.is_none());
                assert_eq!(frame.refinements.len(), 2);
                for &(reg, ty, edge) in &frame.refinements {
                    let mut successor = frame.clone();
                    successor.narrow(reg, ty);
                    let present = (edge == Edge::Target) == taken;
                    assert_eq!(successor.slots[0].ty, if present { value } else { missing });
                }
            }
        }
    }
}

#[test]
fn stored_and_fused_comparisons_agree_on_unboxed_numbers() {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::abstract_frame::Effect;
    use quench_runtime::staged::{Comparison, Step};
    use quench_runtime::typed_ir::Reals;

    let mut stage = Abstract::default();
    let mut frame = AbstractFrame::new(3, Slot::ANY);
    let [left, right] = [R0, R1].map(Operand::register);
    frame.slots[0] = Slot::of_ints(IntRange::singleton(42));
    for n in [41, 42] {
        frame.slots[1] = Slot::of_reals(Reals::of_ints(IntRange::singleton(n)));
        for negated in [true, false] {
            let comparison = Comparison::ValueEquality { negated };
            let store = Row::Binary {
                destination: R2,
                left,
                right,
                operator: comparison.operator().unwrap(),
            };
            let jump = Row::CompareJump {
                left,
                right,
                comparison,
                negate: false,
            };
            frame.effect = None;
            let expected = (n == 42) != negated;
            let result = staged::step(&mut stage, &mut frame, store);
            assert!(matches!(result, Step::Value(_)));
            let bits = frame.slots[2].value.word.as_constant();
            assert_eq!(bits, Some(u64::from(expected)));
            let _ = staged::step(&mut stage, &mut frame, jump);
            assert!(matches!(frame.effect, Some(Effect::Branch(taken)) if taken == expected));
        }
    }
}

fn compare_constant(left: Slot, right: quench_runtime::Value, expected: bool) {
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::abstract_frame::{Constants, Effect};
    use quench_runtime::staged::{Comparison, Constant};
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    frame.slots[0] = left;
    frame.constants = Constants([Some(Constant::untyped(right))].into());
    for negated in [false, true] {
        let row = Row::CompareJump {
            left: Operand::register(R0),
            right: Operand::constant(0).unwrap(),
            comparison: Comparison::ValueEquality { negated },
            negate: false,
        };
        frame.effect = None;
        let _ = staged::step(&mut Abstract::default(), &mut frame, row);
        assert!(
            matches!(frame.effect, Some(Effect::Branch(taken)) if taken == (expected != negated))
        );
    }
}

#[test]
fn integral_float_literals_use_the_proven_numeric_domain() {
    use quench_runtime::Value;
    for n in [i32::MIN, 0, 42, i32::MAX] {
        let left = Slot::of_ints(IntRange::singleton(n));
        for f in [f64::from(n), -0.0, f64::from(n) + 0.5] {
            compare_constant(
                left,
                Value::from_float_bits64(f.to_bits()),
                f64::from(n) == f,
            );
        }
    }
}

#[test]
fn tagged_and_computed_booleans_have_the_same_equality() {
    use quench_runtime::Value;
    for left in [false, true] {
        for bits in [u64::from(left), Value::boolean(left).to_bits()] {
            let slot = Slot {
                value: AbstractValue::constant(bits),
                ty: Type::language(ValueType::Boolean),
            };
            for right in [false, true] {
                compare_constant(slot, Value::boolean(right), left == right);
            }
        }
    }
}

#[test]
fn integral_doubles_do_not_prove_integer_storage() {
    use quench_runtime::Value;
    use quench_runtime::staged::{Constant, abstract_frame::constant_word};

    for n in [i32::MIN, -1, 0, 2, i32::MAX] {
        let (integer, ty) = constant_word(Constant::untyped(Value::integer(n)));
        assert!(ty.is_int32());
        assert_eq!(integer.word.as_constant(), Some(u64::from(n as u32)));
        for bits in [f64::from(n).to_bits(), (-0.0f64).to_bits()] {
            let float = Value::from_float_bits64(bits);
            let (word, ty) = constant_word(Constant::untyped(float));
            assert_eq!(ty, Type::NUMBER);
            assert_eq!(word.word.as_constant(), Some(bits));
        }
    }
}

#[test]
fn bound_comparison_fields_preserve_the_branch_of_the_decoded_row() {
    use quench_runtime::bytecode::{Op, Operand, WideInstruction};
    use quench_runtime::staged::abstract_frame::Effect;
    use quench_runtime::staged::{Comparison, DecodeContext};
    use quench_runtime::vm::operations::binary_operator as op;

    let [left, right] = [R0, R1].map(Operand::register);
    for n in [-1, 0, 1] {
        let mut input = AbstractFrame::new(2, Slot::ANY);
        input.slots[0] = Slot::of_ints(IntRange::singleton(n));
        input.slots[1] = Slot::of_ints(IntRange::singleton(0));
        for (code, expected) in [
            (op::LessThan, n < 0),
            (op::LessEqualThan, n <= 0),
            (op::GreaterThan, n > 0),
            (op::GreaterEqualThan, n >= 0),
        ] {
            let wide = WideInstruction::new(Op::JumpBinaryFalse, code as u16, left.0, right.0, 9);
            let row = Row::decode(wide, DecodeContext::EMPTY).expect("comparison jump");
            let bound = Comparison::of_operator(code).when_false(left, right);
            let mut decoded_frame = input.clone();
            let mut bound_frame = input.clone();
            let _ = staged::step(&mut Abstract::default(), &mut decoded_frame, row);
            let _ = bound.step(&mut Abstract::default(), &mut bound_frame);
            for frame in [decoded_frame, bound_frame] {
                assert!(matches!(frame.effect, Some(Effect::Branch(taken)) if taken != expected));
            }
        }
    }
}

#[test]
fn a_constant_discovered_during_equality_preserves_the_nullish_row() {
    use quench_runtime::Value;
    use quench_runtime::bytecode::Operand;
    use quench_runtime::staged::abstract_frame::{AbstractControl, Constants};
    use quench_runtime::staged::abstract_word::AbstractCond;
    use quench_runtime::staged::{Comparison, Constant, Step};

    let reg = Operand::register(R0);
    let pool = Operand::constant(0).unwrap();
    for (value, expected) in [(Value::NULL, ValueType::Null), (Value::UNDEFINED, ValueType::Undefined)] {
        for ty in [Type::NULLABLE_DIRECT_OBJECT, Type::NULLISH, Type::UNDEFINED, Type::DIRECT_OBJECT_FAMILY] {
            for bits in 0..8 {
                let (strict, negated, negate) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
                let run = |left, right, comparison| {
                    let mut frame = AbstractFrame::new(1, Slot::ANY);
                    frame.slots[0] = Slot::of_type(ty);
                    frame.constants = Constants([Some(Constant::untyped(value))].into());
                    let row = Row::CompareJump { left, right, comparison, negate };
                    let Step::Control(control) = staged::step(&mut Abstract::default(), &mut frame, row) else {
                        panic!("nullish comparison must resolve");
                    };
                    (control, frame.refinements, frame.tagged)
                };
                let specialized = run(reg, pool, Comparison::Nullish { expected, strict, negated });
                let all_match = !strict && ty == Type::NULLISH;
                let none_match = strict && value == Value::UNDEFINED && ty == Type::NULLABLE_DIRECT_OBJECT;
                if all_match || none_match {
                    let taken = all_match ^ negated ^ negate;
                    let answer = if taken { AbstractCond::True } else { AbstractCond::False };
                    assert_eq!(specialized.0, AbstractControl::Branch(answer));
                    assert!(specialized.2.is_none(), "the union alone decides this branch");
                }
                for (left, right) in [(reg, pool), (pool, reg)] {
                    assert_eq!(run(left, right, Comparison::Equality { strict, negated }), specialized);
                    if strict {
                        assert_eq!(run(left, right, Comparison::ValueEquality { negated }), specialized);
                    }
                }
            }
        }
    }
}
