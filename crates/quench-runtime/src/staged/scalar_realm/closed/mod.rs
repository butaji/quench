//! Closed execution for scalar module entries.

pub(crate) mod exact;
mod host;
pub mod io;
pub(crate) mod number;
mod plan;
mod run;
mod slot;

pub(crate) struct Bare {
    lua_constants: Vec<Option<exact::ExactNumber>>,
    lua_parser: &'static crate::staged::host_rows::NumberParser,
    counted_adds: Vec<Option<exact::CountedAddPlan>>,
}
pub(crate) struct Module {
    constants: Vec<Value>,
    loops: Vec<Option<number::RelationalPlan>>,
}

pub(crate) fn prepare_bare(proof: &super::ScalarProof) -> Option<ClosedProgram<'_, Bare>> {
    plan::prepare_bare(proof)
}

pub(crate) fn prepare_module(proof: &super::ScalarProof) -> Option<ClosedProgram<'_, Module>> {
    plan::prepare_module(proof)
}

use crate::Value;
use crate::bytecode::{ResidualProgram, WideInstruction};
use crate::staged::Operation;

pub(crate) struct ClosedProgram<'a, P> {
    program: &'a ResidualProgram,
    rows: &'a [(WideInstruction, Operation<u64, ()>)],
    projection: P,
}
