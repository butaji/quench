//! The name, environment and iteration rows on the interpreter's stage (`Concrete`).
use crate::Value;
use crate::bytecode::{Op, Operand, Register, WideInstruction};
use crate::heap::EnvironmentSlots;
use crate::staged::Operation as Row;
use crate::staged::test_frame::{Hooks, TestFrame};
use crate::staged::{
    ArithFrame, Concrete, Constant, Edge, EnvironmentFrame, GatheredCall, GeneralBinary,
    GlobalBinding, GlobalFrame, GlobalName, LocalStep, Operation, Protocol, Step, step,
};
use crate::typed_ir::Type;
mod environment_and_calls;
mod name_reads;

/// The test frame of the names rows: a register file whose names, environment, global and host
/// callouts answer, recording what they are asked.
fn names_frame(registers: usize) -> TestFrame<'static> {
    TestFrame::with(
        vec![0; registers],
        Hooks {
            names: true,
            ..Default::default()
        },
    )
}

fn run(frame: &mut TestFrame<'_>, operation: Row<u64, ()>) -> Step<u64, Edge> {
    step(&mut Concrete::new(std::ptr::null()), frame, operation)
}
