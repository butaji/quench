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

/// Compose an idempotent transfer over a finite number of visits. The
/// guarded read requires a first visit. The other exit must discard the
/// receiver, so it needs no assumption about the number of visits.
#[cold]
pub(super) fn counted(stage: &mut Abstract, program: &ResidualProgram, ctx: super::DecodeContext<'_>,
    source: &Body<'_>, body: &mut Solved, facts: &super::Summaries<'_>,
    readers: &mut super::super::Readers, index: usize, pc: usize) -> Option<()> {
    use super::{Op, Origin, Stored};
    let visit = source.covered_visit(stage, ctx, &body.before, pc)?;
    let Stored::CountedReceiver { site, producer, method, counter_start, .. } = visit.origin else { return None };
    let transfer = facts.updates[visit.id as usize].as_ref()?;
    let initial = facts.fresh[producer as usize].as_ref()?;
    let atom = transfer.initialized(stage, initial)?;
    let update = transfer.update();
    if site != update.site || atom == method || stage.escaped() { return None }
    let receiver = visit.receiver;
    let origin = Origin { lookup: visit.call - 1 - usize::from(counter_start.is_some()),
        producer, pc: visit.make, site, receiver };
    if !origin.private(stage, body, facts.results[producer as usize].as_ref()?, Some(initial)) { return None }
    if stage.bare.is_none() { Store::own_literal(stage, site, method)?; }
    let code = &source.code;
    let dead = |at, reg| source.dead_at(program, body.source, at, reg);
    let guard = code[visit.exit];
    if !dead(guard.jump_target() as usize, receiver)
        || crate::staged::meaning_residual::reads_register(guard, receiver)
        || !program.function(body.source as usize).handlers.is_empty() { return None }
    for at in visit.make..visit.exit {
        let ins = code[at];
        body.before[at].as_ref()?;
        if ins.returns_from_frame() || ins.writes_current_this()
            || (at != visit.make && ins.written_registers().any(|r| !dead(visit.exit, r)))
            || (at < origin.lookup - 1 && ins.op() == Op::Move && ins.register_b() == receiver)
        { return None }
    }
    let read = update.covered_read(stage, program, source, body, visit.exit, visit.load, receiver)?;
    if read.end() != pc || !dead(pc + 1, receiver) { return None }
    read.retire(readers, body, index);
    Chain { origin, method, pc: visit.exit - 1, update, initial: Some(initial) }.retire(stage, body, readers, index);
    // A compared loop ends in an unconditional back edge. Select the
    // exit at its header so every reachable block still has a terminator.
    if code[visit.test].op() == Op::JumpBinaryFalse {
        body.before[visit.test].as_mut().unwrap().effect = Some(super::Effect::Branch(true));
        body.before[visit.test + 1..visit.exit].fill_with(|| None);
    }
    Some(())
}

impl super::Update {
    /// Resolve the same nested projection whether the whole call or only
    /// its private initialization can be retired.
    pub(super) fn covered_read(&self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>,
        body: &Solved, exit: usize, load: usize, receiver: super::Register) -> Option<Projection> {
        for at in exit + 1..load {
            if !Store::preserves(receiver, stage, source.code[at], body.before[at].as_ref()?) { return None }
        }
        let (key, _) = Store::receiver_read(stage, source.code[load], body.before[load].as_ref()?, receiver, self.site)?;
        let (atom, child) = self.fields.single()?;
        if atom != key { return None }
        Store::returned(exit, self.site, atom, receiver, child).project(stage, (program, source), body, load)
    }
}
