//! Specializing dispatch to the known kind must preserve the abstract row's
//! word, register facts and exits, including the refinements on branch edges.

use quench_runtime::Value;
use quench_runtime::bytecode::Register;
use quench_runtime::staged::{
    Constant, Operation, Step, TruthRule,
    abstract_frame::{AbstractControl, AbstractFrame, Slot},
    abstract_stage::{Abstract, AbstractValue},
    abstract_word::AbstractCond,
    step, step_apart,
};

type Row = Operation<AbstractValue, ()>;

const R0: Register = Register::from_raw(0);
const R1: Register = Register::from_raw(1);
const R2: Register = Register::from_raw(2);

fn compare_projection(rows: &[Row]) -> Step<AbstractValue, AbstractControl> {
    let mut outcome = Step::Unresolved;
    let mut dynamic = Abstract::open(false);
    let mut specialized = Abstract::open(false);
    let mut left = AbstractFrame::new(3, Slot::ANY);
    let mut right = left.clone();
    for &row in rows {
        let actual = step_apart(&mut specialized, &mut right, row);
        let expected = step(&mut dynamic, &mut left, row);
        match (&actual, &expected) {
            (Step::Value(a), Step::Value(b)) => assert_eq!(a, b),
            (Step::Control(a), Step::Control(b)) => assert_eq!(a, b),
            (Step::Unresolved, Step::Unresolved) => {}
            _ => panic!("specialization changed the exit of kind {}", row.kind()),
        }
        assert_eq!(left.slots, right.slots);
        assert_eq!(left.refinements, right.refinements);
        assert_eq!(left.bounds, right.bounds);
        assert_eq!(dynamic.missed(), specialized.missed());
        outcome = actual;
    }
    outcome
}

#[test]
fn specializing_composed_rows_preserves_each_language_truth_rule() {
    for truth in [TruthRule::Coercive, TruthRule::NullishOrFalse] {
        for value in [
            Value::TRUE,
            Value::FALSE,
            Value::NULL,
            Value::integer(0),
            Value::number(-0.5),
        ] {
            let result = compare_projection(&[
                Operation::LoadConst {
                    destination: R0,
                    constant: Constant::untyped(value),
                },
                Operation::Move {
                    destination: R1,
                    source: R0,
                },
                Operation::LogicalNot {
                    destination: R2,
                    source: R1,
                    truth,
                },
                Operation::JumpIf {
                    register: R2,
                    taken: true,
                    truth,
                },
            ]);
            let falsy = value == Value::FALSE
                || value == Value::NULL
                || (truth == TruthRule::Coercive && value == Value::integer(0));
            assert!(
                matches!(result, Step::Control(AbstractControl::Branch(c)) if c == AbstractCond::of(falsy))
            );
        }
    }
}

#[test]
fn specializing_exits_preserves_the_returned_or_raised_register() {
    for exit in [
        Operation::Return { source: R1 },
        Operation::Throw { source: R1 },
    ] {
        compare_projection(&[Operation::Void { destination: R1 }, exit]);
    }
}

#[test]
fn specializing_a_nullish_coercion_preserves_the_miss() {
    let result = compare_projection(&[
        Operation::LoadConst {
            destination: R0,
            constant: Constant::untyped(Value::NULL),
        },
        Operation::RequireObjectCoercible { register: R0 },
    ]);
    assert!(matches!(result, Step::Unresolved));
}
