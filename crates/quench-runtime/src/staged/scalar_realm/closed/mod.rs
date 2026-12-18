//! Closed execution for scalar module entries.

mod host;
pub mod io;
pub(crate) mod number;
mod plan;
mod run;
mod slot;

pub(crate) fn prepare_with_proof(proof: &super::ScalarProof) -> Option<ClosedProgram<'_>> {
    plan::prepare_with_proof(proof)
}

use crate::Value;
use crate::bytecode::{ResidualProgram, WideInstruction};
use crate::staged::Operation;

pub(crate) struct ClosedProgram<'a> {
    program: &'a ResidualProgram,
    rows: Vec<(WideInstruction, Operation<u64, ()>)>,
    constants: Vec<Value>,
    loops: Vec<Option<number::RelationalPlan>>,
}
