//! Closed execution for scalar module entries.

pub(crate) mod exact;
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
    lua_constants: Vec<Option<exact::ExactNumber>>,
    lua_parser: Option<&'static crate::staged::host_rows::NumberParser>,
    loops: Vec<Option<number::RelationalPlan>>,
    counted_adds: Vec<Option<exact::CountedAddPlan>>,
}
