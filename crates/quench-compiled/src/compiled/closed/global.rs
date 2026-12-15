//! Global specialization of staged rows. Publication supplies an entry
//! and receives the same solved summaries, storage and allocation plan.
use super::Storage;
use crate::compiled::object_slots::Emit;
use quench_runtime::ResidualProgram;
use quench_runtime::staged::DecodeContext;
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::{AbstractFrame, Slot};
use quench_runtime::staged::abstract_stage::Abstract;
use quench_runtime::staged::lifetime::{self, AllocationPlan};
use quench_runtime::vm::specializer::Specializer;

pub struct Global<'a> {
    pub entry: u32,
    pub stage: Abstract,
    pub context: DecodeContext<'a>,
}

pub struct Residual {
    pub stage: Abstract,
    pub solved: Vec<Option<Solved>>,
    pub storage: Storage,
    pub plans: Vec<AllocationPlan>,
}

impl Specializer for Global<'_> {
    type Residual = Residual;

    fn specialize(mut self, program: &ResidualProgram) -> Result<Residual, String> {
        if self.entry as usize >= program.functions.len() {
            return Err("closed program has no such entry".into());
        }
        // Neither the receiver nor arguments supplied from outside are static.
        let width = program.lowered_function(self.entry as usize).registers;
        let mut frame = AbstractFrame::new(usize::from(width), Slot::ANY);
        frame.slots.fill(Slot::ANY);
        let solved =
            Emit::rows(&mut self.stage, self.context, (self.entry, frame)).specialize(program)?;
        let storage = Storage::of(&self.stage, &solved)?;
        let plans = lifetime::plans(&self.stage, &solved);
        Ok(Residual {
            stage: self.stage,
            solved,
            storage,
            plans,
        })
    }
}
