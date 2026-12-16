//! A receiver can die after any number of independent projections. Stop at
//! the first unproven use. The caller still checks liveness before retirement.
use super::{Abstract, Body, Chain, elements::IndexedRead, ResidualProgram, Solved, Store};
use super::super::nested::Projection;

pub(super) struct Reads {
    pub(super) named: Vec<Projection>,
    pub(super) indexed: Option<IndexedRead>,
}

impl Chain<'_> {
    #[cold]
    pub(super) fn projections(&self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &Solved)
        -> Option<Reads> {
        let mut reads = Reads { named: Vec::new(), indexed: None };
        let receiver = self.origin.receiver;
        let mut after = self.pc;
        while let Some((pc, atom, dst)) = Store::first_field(stage, source, body, after, receiver, self.update.site) {
            // The same proven receiver load selects either a value or a child.
            if let Some(child) = self.update.element.filter(|child| child.field == atom) {
                reads.indexed = Some(child.consumer(stage, source, body, pc, dst)?);
                break
            }
            let value = self.update.field(stage, atom, self.initial)?;
            let store = Store::returned(after, self.update.site, atom, receiver, value);
            let read = store.project(stage, (program, source), body, pc)?;
            after = read.end();
            reads.named.push(read);
            if self.update.element.is_none() && self.update.fields.single().is_some() { break }
            if !self.receiver_preserved(source, pc, after)? { break }
            if source.dead_at(program, body.source, after + 1, receiver) { break }
        }
        Some(reads)
    }

    #[cold]
    fn receiver_preserved(&self, source: &Body<'_>, pc: usize, end: usize) -> Option<bool> {
        let receiver = self.origin.receiver;
        if source.code[pc].defined_register() == Some(receiver) && pc != end { return None }
        Some(!source.code[pc..=end].iter().any(|ins| ins.written_registers().any(|r| r == receiver)))
    }
}
