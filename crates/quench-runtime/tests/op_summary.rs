//! One product traversal must agree with both independently demanded projections.
use quench_rows::{Effects, Ir};
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::{
    self, DecodeContext, Operation,
    abstract_frame::{AbstractFrame, Slot},
    abstract_stage::AbstractValue,
    op_summary::{cost_of_op, effects_of_op},
    sem_fold::{Summarized, Summary},
};

fn interpret<S: Summary>(operation: Operation<AbstractValue, ()>) -> S {
    let mut stage = Summarized::<S>::default();
    let mut frame = AbstractFrame::new(1, Slot::ANY);
    staged::step(&mut stage, &mut frame, operation);
    stage.summary()
}

#[test]
fn projections_agree_with_independent_rows() {
    let mut numbers = 0;
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).unwrap();
        let instruction = WideInstruction::new(op, 0, 0, 0, 0);
        let Some(row) =
            Operation::decode_projected(instruction, DecodeContext::EMPTY, (|| (), ()), false)
                .or_else(|| Operation::decode_lane(instruction))
        else {
            continue;
        };
        let expected = interpret::<(Effects, Ir)>(row);
        if matches!(row, Operation::Number(_)) {
            // The outer Number marker admits every inner numeric variant.
            let mut stage = Summarized::<(Effects, Ir)>::default();
            let mut frame = AbstractFrame::new(1, Slot::ANY);
            staged::step_number_of::<staged::op_kind::kind_types::Number_, _, _>(
                &mut stage, &mut frame, row,
            );
            assert_eq!(stage.summary(), expected, "{op:?}");
            numbers += 1;
        }
        let actual = if index % 2 == 0 {
            (effects_of_op(op), cost_of_op(op))
        } else {
            let cost = cost_of_op(op);
            (effects_of_op(op), cost)
        };
        assert_eq!(actual, expected, "{op:?}");
    }
    assert!(numbers > 0, "expected numeric operations in the opcode catalog");
}

fn pair() -> (WideInstruction, [WideInstruction; 4]) {
    (
        WideInstruction::new(Op::SuperConstArrayObject2, 3, 0, 0, 0),
        [
            WideInstruction::new(Op::MakeConstArray, 0, 0, 0, 0),
            WideInstruction::new(Op::Binary, 1, 0, 0, 0),
            WideInstruction::new(Op::Binary, 2, 1, 0, 0),
            WideInstruction::new(Op::MakeObject2, 3, 0, 2, 0),
        ],
    )
}

#[test]
fn invalid_pair_never_consumes_an_allocation_proof() {
    let (op, parts) = pair();
    for index in 0..parts.len() {
        let mut invalid = parts;
        invalid[index] = WideInstruction::new(Op::Nop, 0, 0, 0, 0);
        assert!(
            Operation::<AbstractValue, ()>::decode_literal_with(op, Some(invalid), || {
                panic!("proof requested before validating part {index}")
            })
            .is_none()
        );
    }
}

#[test]
fn fused_pair_preserves_the_four_rows() {
    let (op, parts) = pair();
    let mut proofs = 0;
    let fused = Operation::decode_literal_with(op, Some(parts), || proofs += 1).unwrap();
    assert_eq!(proofs, 2);
    let binary = |i: WideInstruction| Operation::Binary {
        destination: i.result_register(),
        left: i.operand_b(),
        right: i.operand_c(),
        operator: i.binary_operator(),
    };
    let expanded = [
        Operation::decode_literal(parts[0], || ()).unwrap(),
        binary(parts[1]),
        binary(parts[2]),
        Operation::decode_literal(parts[3], || ()).unwrap(),
    ];
    let run = |rows: &[Operation<AbstractValue, ()>]| {
        let mut stage = Summarized::<(Effects, Ir)>::default();
        let mut frame = AbstractFrame::new(4, Slot::ANY);
        for &row in rows {
            assert!(matches!(
                staged::step(&mut stage, &mut frame, row),
                staged::Step::Value(_)
            ));
        }
        (
            stage.summary(),
            std::array::from_fn::<_, 4, _>(|i| frame.slots[i]),
        )
    };
    assert_eq!(run(&[fused]), run(&expanded));
}

#[test]
fn iterator_result_uses_the_source_register_with_either_pattern_flag() {
    use quench_runtime::bytecode::Register;
    use quench_runtime::staged::meaning_fast::require_iterator_result_operand;

    for flag in [0, 1] {
        for source in [0, 1, 256] {
            let record = WideInstruction::new(Op::RequireIteratorResult, flag, source, 0, 0);
            assert_eq!(
                require_iterator_result_operand(record),
                Some(Register::from_raw(source))
            );
        }
    }
}

#[test]
fn decoded_rows_are_independent_of_the_stages_loaded_words() {
    fn kind<W>(instruction: WideInstruction, discard: bool) -> Option<u16> {
        Operation::<W, ()>::decode_projected(instruction, DecodeContext::EMPTY, (|| (), ()), discard)
            .map(|row| row.kind())
    }

    type Unloaded = std::convert::Infallible;
    assert!(size_of::<Operation<Unloaded, ()>>() < size_of::<Operation<AbstractValue, ()>>());
    for index in 0..Op::COUNT {
        let op = Op::from_index(index).unwrap();
        let instruction = WideInstruction::new(op, 0, 0, 0, 0);
        for discard in [false, true] {
            assert_eq!(
                kind::<Unloaded>(instruction, discard),
                kind::<AbstractValue>(instruction, discard),
                "{op:?}, discard={discard}"
            );
        }
    }
}

#[test]
fn rest_view_projection_agrees_with_the_decoder_and_the_call_role() {
    use quench_runtime::bytecode::{ImmediateLayout, Register, Traits};
    use staged::meaning_facts::{is_rest_spread_operation, spreads_rest_view};

    let mut carriers = 0;
    for op in (0..Op::COUNT).filter_map(Op::from_index) {
        let rest = op.traits().has(Traits::REST_SPREAD_CALL);
        carriers += usize::from(rest);
        let check = |imm, expected| {
            let record = WideInstruction::new(op, 0, 0, 0, imm);
            let decoded = Operation::<u64, ()>::decode_names(record);
            assert_eq!(spreads_rest_view(record), expected, "{op:?} {imm:#x}");
            assert_eq!(is_rest_spread_operation(decoded.as_ref()), expected, "{op:?} {imm:#x}");
        };
        check(0, rest);
        if matches!(
            op.immediate_layout(),
            ImmediateLayout::SingleArgumentCallWindowWithEvalFlags
        ) {
            for (direct, parameter) in [(false, false), (true, false), (false, true), (true, true)] {
                let imm = ImmediateLayout::call_immediate(Register::from_raw(7), 1, direct, parameter);
                check(imm, rest && !direct && !parameter);
            }
        }
    }
    assert!(carriers > 0);
}
