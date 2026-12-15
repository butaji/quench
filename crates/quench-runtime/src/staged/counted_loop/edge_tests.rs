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
    for static_range in [true, false] {
        code.emit_counted_loop_prep(base, static_range, 70001);
        assert_eq!(
            code.0.and_then(CountedLoop::decode),
            Some(CountedLoop {
                window,
                phase: LoopPhase::Prep { static_range },
                target: 70001,
            })
        );
    }
    code.emit_counted_loop_step(register, base, 23);
    assert_eq!(
        code.0.and_then(CountedLoop::decode),
        Some(CountedLoop {
            window,
            phase: LoopPhase::Step { register },
            target: 23,
        })
    );
}

#[test]
fn malformed_loop_edges_cannot_authorize_a_step() {
    for record in [
        WideInstruction::new(Op::CountedLoopPrep, 17, 0, 2, 3),
        WideInstruction::new(Op::CountedLoopPrep, u16::MAX, 0, 1, 3),
        WideInstruction::new(Op::CountedLoopStep, 7, u16::MAX, 0, 3),
    ] {
        assert!(CountedLoop::decode(record).is_none());
    }
}
