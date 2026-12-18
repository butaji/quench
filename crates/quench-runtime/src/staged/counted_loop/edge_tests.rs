use super::*;
use crate::bytecode::{Emit, LOOP_WINDOW_LEN, Pc};

#[test]
fn windows_agree_with_the_register_file_domain() {
    for raw in 0..=u16::MAX {
        let window = LoopWindow::new(Register::from_raw(raw));
        let end = usize::from(raw) + usize::from(LOOP_WINDOW_LEN);
        assert_eq!(window.is_some(), end <= usize::from(u16::MAX));
        if let Some(w) = window {
            let registers = [w.counter(), w.limit(), w.step(), w.remaining(), w.mode()];
            assert!(
                registers
                    .into_iter()
                    .map(Register::index)
                    .eq(usize::from(raw)..end)
            );
        }
    }
}

#[derive(Default)]
struct Capture(Option<WideInstruction>);

impl Emit for Capture {
    fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        self.0 = Some(WideInstruction::new(op, a.raw(), b.raw(), c.raw(), imm));
        Pc::from(0usize)
    }
}

#[test]
fn generated_edges_round_trip_without_losing_the_phase_or_target() {
    let mut code = Capture::default();
    let base = Register::from_raw(17);
    let register = Register::from_raw(301);
    let window = LoopWindow::new(base).unwrap();
    code.emit_counted_loop_prep(base, 70001);
    assert_eq!(
        code.0.and_then(CountedLoop::decode).map(|edge| (edge.window, edge.phase, edge.target)),
        Some((window, LoopPhase::Prep, 70001))
    );
    code.emit_counted_loop_step(register, base, 23);
    assert_eq!(
        code.0.and_then(CountedLoop::decode).map(|edge| (edge.window, edge.phase, edge.target)),
            Some((window, LoopPhase::Step { register }, 23))
    );
}

#[test]
fn malformed_loop_edges_cannot_authorize_a_step() {
    for record in [
        WideInstruction::new(Op::CountedLoopPrep, u16::MAX, 0, 1, 3),
        WideInstruction::new(Op::CountedLoopStep, 7, u16::MAX, 0, 3),
    ] {
        assert!(CountedLoop::decode(record).is_none());
    }
}

fn run_prep(counter: crate::Value, limit: crate::Value, step: crate::Value) -> Option<(i32, i32, bool)> {
    use crate::staged::{Concrete, Edge, Step, test_frame::{Hooks, TestFrame}};
    let sentinel = crate::Value::UNDEFINED.to_bits();
    let window = LoopWindow::new(Register::from_raw(0)).unwrap();
    let mut frame = TestFrame::with(
        vec![counter.to_bits(), limit.to_bits(), step.to_bits(), sentinel, sentinel],
        Hooks { tagged_number_fact: Some(()), boxed_ints: true, ..Default::default() },
    );
    let mut stage = Concrete::over(Default::default());
    match integer_prepare(&mut stage, &mut frame, window) {
        Step::Control(edge) => {
            let rem = crate::Value::from_bits(frame.word(window.remaining())).as_int().unwrap();
            let mode = crate::Value::from_bits(frame.word(window.mode())).as_int().unwrap();
            Some((rem, mode, edge == Edge::Target))
        }
        Step::Unresolved => {
            assert_eq!(frame.word(window.remaining()), sentinel);
            assert_eq!(frame.word(window.mode()), sentinel);
            None
        }
        Step::Value(_) => unreachable!("prepare returns Control or Unresolved"),
    }
}

#[test]
fn integer_prepare_handles_ascending_descending_and_skip() {
    let i = crate::Value::integer;
    let rem_mode = MODE_REM as i32;
    let skip_mode = MODE_SKIP as i32;
    assert_eq!(run_prep(i(1), i(10), i(1)), Some((9, rem_mode, false)));
    assert_eq!(run_prep(i(1), i(10), i(3)), Some((3, rem_mode, false)));
    assert_eq!(run_prep(i(1), i(1), i(1)), Some((0, rem_mode, false)));
    assert_eq!(run_prep(i(10), i(1), i(-1)), Some((9, rem_mode, false)));
    assert_eq!(run_prep(i(10), i(1), i(-4)), Some((2, rem_mode, false)));
    assert_eq!(run_prep(i(10), i(1), i(1)), Some((0, skip_mode, true)));
    assert_eq!(run_prep(i(1), i(10), i(-1)), Some((0, skip_mode, true)));
    assert_eq!(run_prep(i(i32::MAX), i(i32::MIN), i(i32::MIN)), Some((1, rem_mode, false)));
    assert_eq!(run_prep(i(0), i(i32::MIN), i(1)), Some((0, skip_mode, true)));
}

#[test]
fn integer_prepare_leaves_zero_step_float_and_count_overflow() {
    let i = crate::Value::integer;
    assert_eq!(run_prep(i(1), i(10), i(0)), None);
    assert_eq!(run_prep(crate::Value::number(1.5), i(10), i(1)), None);
    assert_eq!(run_prep(i(1), crate::Value::number(10.5), i(1)), None);
    assert_eq!(run_prep(i(1), i(10), crate::Value::number(0.5)), None);
    assert_eq!(run_prep(i(i32::MIN), i(i32::MAX), i(1)), None);
    assert_eq!(run_prep(i(-10), i(i32::MAX), i(1)), None);
}
