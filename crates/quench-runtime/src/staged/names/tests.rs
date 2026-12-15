//! The name, environment and iteration rows on the interpreter's stage.
use crate::Value;
use crate::bytecode::{Op, Operand, WideInstruction};
use crate::staged::test_frame::{Hooks, TestFrame};
use crate::staged::{Edge, GeneralBinary, Operation as Row, Protocol, Step, step};
mod environment_and_calls;
mod name_reads;

/// A frame over `registers` words whose name, environment and host callouts answer and record what
/// they are asked; a test declines them by clearing `answers`.
fn names_frame(registers: usize) -> TestFrame<'static> {
    TestFrame::with(
        vec![0; registers],
        Hooks {
            names: true,
            answers: true,
            ..Default::default()
        },
    )
}

fn run(frame: &mut TestFrame<'_>, operation: Row<u64, ()>) -> Step<u64, Edge> {
    step(&mut crate::staged::tests::stage(), frame, operation)
}
