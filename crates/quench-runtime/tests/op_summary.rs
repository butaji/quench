//! The cached product must project to each independent interpretation of the same row.
use quench_rows::{Effects, Ir};
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::{
    self, DecodeContext, Operation,
    abstract_frame::{AbstractFrame, Slot},
    abstract_stage::AbstractValue,
    op_summary::{cost_of_op, effects_of_op},
    sem_fold::{Summarized, Summary},
};

fn independent<S: Summary>(operation: Operation<AbstractValue, ()>) -> S {
    let mut stage = Summarized::<S>::default();
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    staged::step(&mut stage, &mut frame, operation);
    stage.summary()
}

#[test]
fn projections_agree_with_independent_rows() {
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).unwrap();
        let instruction = WideInstruction::new(op, 0, 0, 0, 0);
        let Some(row) =
            Operation::decode_projected(instruction, DecodeContext::EMPTY, (|| (), ()), false)
                .or_else(|| Operation::decode_lane(instruction))
        else {
            continue;
        };
        let expected = (independent::<Effects>(row), independent::<Ir>(row));
        let actual = if index % 2 == 0 {
            (effects_of_op(op), cost_of_op(op))
        } else {
            let cost = cost_of_op(op);
            (effects_of_op(op), cost)
        };
        assert_eq!(actual, expected, "{op:?}");
    }
}
