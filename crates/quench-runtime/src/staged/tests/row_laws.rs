//! Compare the composed and separately projected effects, then compare
//! specialization with the unrestricted dispatcher on the same inputs.
use super::*;
use crate::staged::{counted_loop::LoopPhase, register_frame::Row};

fn frame(words: &[u64]) -> ConcreteFrame<'static> {
    ConcreteFrame {
        registers: words.to_vec(),
        heap: None,
    }
}

#[test]
fn projecting_a_sequence_preserves_write_order_and_branch() {
    let heap = Heap::new();
    let mut stage = Concrete::reading(&heap);
    for taken in [false, true] {
        for destination in [0, 1].map(Register::from_raw) {
            let mut separate = frame(&[0, 0]);
            separate.write(&mut stage, Register::from_raw(0), 11, ());
            separate.write(&mut stage, destination, 22, ());
            let edge = separate.branch(&mut stage, taken);
            let mut composed = frame(&[0, 0]);
            let result = Row::write(Register::from_raw(0), 11, ())
                .seq(Row::write(destination, 22, ()))
                .branch(&mut stage, &mut composed, taken);
            assert!(matches!(result, Step::Control(actual) if actual == edge));
            assert_eq!(composed.registers, separate.registers);
        }
    }
}

#[test]
fn specializing_a_counted_row_preserves_edges_and_registers() {
    let heap = Heap::new();
    let mut stage = Concrete::reading(&heap);
    for (first, limit, stride) in [(1, 4, 1), (4, 1, -2), (4, 1, 1), (1, 4, 0)] {
        let words = [first, limit, stride, 0, 0, 0].map(|n| Value::integer(n).to_bits());
        assert_counted_phases_agree(&mut stage, words, stride);
    }
}

/// Runs the phases of one counted loop over `words` through the general and the specialized
/// dispatchers, and the flow dispatcher, asserting that they agree on the registers and on each
/// phase's outcome until the loop's edge.
fn assert_counted_phases_agree(stage: &mut Concrete, words: [u64; 6], stride: i32) {
    let mut general = frame(&words);
    let mut specialized = frame(&words);
    let prep = LoopPhase::Prep;
    let advance = LoopPhase::Step { register: Register::from_raw(5) };
    for phase in [prep, advance, advance] {
        let op = Operation::CountedLoop(CountedLoop {
            phase,
            window: crate::bytecode::LoopWindow::from_base(Register::from_raw(0)),
            target: 15,
            trips: None,
        });
        let expected = step(&mut *stage, &mut general, op);
        let actual =
            step_of::<op_kind::kind_types::CountedLoop_, _, _>(&mut *stage, &mut specialized, op);
        let flow_result = step_flow(&mut *stage, &mut flow, op);
        assert_eq!(general.registers, specialized.registers);
        assert_eq!(flow.registers, general.registers);
        match (expected, actual, flow_result) {
            (Step::Unresolved, Step::Unresolved, Step::Unresolved) => {
                assert_eq!(stride, 0);
                assert_eq!(specialized.registers, words);
                break;
            }
            (Step::Control(a), Step::Control(b), Step::Control(c)) => {
                assert_eq!(a, c);
                assert_eq!(a, b);
                if (phase == prep) == (a == Edge::Target) {
                    break;
                }
            }
            _ => panic!("specialized loop changed the outcome"),
        }
    }
}

#[test]
fn relocating_a_counted_edge_preserves_the_row_and_its_window() {
    use crate::bytecode::{LoopWindow, Op, WideInstruction};
    let decode = |op, a, b, c, target| {
        let instruction = WideInstruction::new(op, a, b, c, target);
        let Some(Operation::CountedLoop(CountedLoop { phase, window, .. })) =
            Operation::<u64, ()>::decode(instruction, DecodeContext::EMPTY)
        else {
            panic!("counted row did not decode");
        };
        (phase, window)
    };
    let window = LoopWindow::from_base(Register::from_raw(7));
    for target in [0, 1, 1024] {
        assert_eq!(decode(Op::CountedLoopPrep, 7, 0, 0, target), (LoopPhase::Prep, window));
        assert_eq!(
            decode(Op::CountedLoopStep, 12, 7, 0, target),
            (LoopPhase::Step { register: Register::from_raw(12) }, window)
        );
    }
}
