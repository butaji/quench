//! A receiver can die after any number of independent projections. Stop at
//! the first unproven use. The caller still checks liveness before retirement.
use super::{Abstract, Body, Chain, ResidualProgram, Solved};
use super::super::nested::Projection;

impl Chain<'_> {
    #[cold]
    pub(super) fn projections(&self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &Solved)
        -> Option<Vec<Projection>> {
        let mut reads = Vec::new();
        let receiver = self.origin.receiver;
        let mut after = self.pc;
        while let Some(store) = self.update.projection(stage, source, body, after, receiver) {
            let Some(pc) = store.consumer(stage, source, body) else { break };
            let read = store.project(stage, (program, source), body, pc)?;
            after = read.end();
            reads.push(read);
            if self.update.element.is_some() || self.update.fields.single().is_some() { break }
            if source.code[pc..=after].iter().any(|ins| ins.written_registers().any(|r| r == receiver)) {
                if source.code[pc].defined_register() == Some(receiver) && pc != after { return None }
                break
            }
            if source.dead_at(program, body.source, after + 1, receiver) { break }
        }
        Some(reads)
    }
}
