//! Carry private writes through the caller's normal edge.
//! All values still come from the same abstract interpreter rows used at retirement.
use super::{Abstract, Calls, DecodeContext, Element, Invocation, Origin, Register, Slot, Snapshot, Solved, Store, Update, WideInstruction, quiet, views};
use crate::staged::abstract_frame::AbstractFrame;
use crate::staged::program_set::ProgramSet;

#[derive(Clone, Default, PartialEq)]
pub(in crate::staged::abstract_program) struct Summary {
    update: Option<Update>,
    pub(super) result: Option<super::ArgumentField>,
    pub(super) indexed: Option<super::elements::IndexedResult>,
    pub(super) writes: Option<super::elements::Writes>,
}

/// Locate the last operation before a normal return. A literal return
/// value can be prepared after the write, but no edge may bypass it.
pub(super) fn return_tail(set: &ProgramSet<'_>, body: &Solved) -> Option<(usize, usize)> {
    use super::Op;
    let f = set.record(body.source);
    let end = body.before.iter().rposition(Option::is_some)?;
    if f.instruction_at(end).op() != Op::Return || body.leaders.contains(end) { return None }
    let mut pc = end.checked_sub(1)?;
    if f.instruction_at(pc).op() == Op::LoadConst {
        if body.leaders.contains(pc) || body.before[pc].as_ref()?.effect.is_some() { return None }
        pc = pc.checked_sub(1)?;
    }
    // Both summaries need the original receiver on every normal exit.
    // The solved body has no entry snapshot for an unreachable return.
    for (prior, row) in f.instructions().zip(&body.before).take(end) {
        if row.is_none() { continue }
        if prior.returns_from_frame() || prior.op() == Op::Return || prior.written_registers().any(|r| r.index() == 0) {
            return None
        }
    }
    Some((pc, end))
}

/// A final private write dominates every normal return. Preserve its
/// integer range independently of earlier values joined into the heap.
fn final_field(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<super::ArgumentField> {
    use super::{Access, Effect, Op, Stored};
    let entry = body.entries.first()?.as_ref()?;
    let f = set.record(body.source);
    if !f.handlers.is_empty() || f.kind.is_async() || f.kind.is_generator() || !body.edge_checks.is_empty() { return None }
    let (pc, _) = return_tail(set, body)?;
    let ins = f.instruction_at(pc);
    if !matches!(ins.op(), Op::SetField | Op::SetFieldStrict) || ins.register_b().index() != 0 { return None }
    let row = body.before[pc].as_ref()?;
    let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
    let site = views::single(stage, base)?;
    if !entry.stored.iter().any(|cell| matches!(cell, Stored::ArgumentField(field)
        if field.site == site && field.atom == atom && field.value.is_int32())) { return None }
    Store::argument_field(stage, site, atom)?;
    let range = row.slots[src.index()].ty.int_range()?;
    range.fits_int32().then_some(super::ArgumentField { site, atom, value: range })
}

impl Calls {
    pub(in crate::staged::abstract_program) fn summarize_update(&mut self, stage: &mut Abstract, set: &ProgramSet<'_>, id: usize, body: &Solved) {
        if !stage.closed() || set.programs().count() != 1 { return }
        let next = Summary {
            result: final_field(stage, set, body),
            update: self.receiver_update(stage, set, body),
            indexed: super::elements::IndexedResult::prove(stage, set, body),
            writes: super::elements::Writes::prove(self, stage, set, body),
        };
        if self.updates[id] != next {
            self.updates[id] = next;
            self.wake_callers(id);
        }
    }

    #[cold]
    fn receiver_update(&self, stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<Update> {
        let entry = body.entries.first()?.as_ref()?;
        if !entry.stored.iter().any(|s| matches!(s, super::Stored::Receiver(..))) { return None }
        let (program, _) = set.function(body.source);
        let quiet = quiet::Quiet::live(set.context(body.source), &self.proofs);
        Update::prove(stage, program, body, &quiet, &self.proofs).filter(|u| u.element.is_some() || u.fields.single().is_none())
    }

    pub(in crate::staged) fn post(&self, stage: &mut Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, context: DecodeContext<'_>, id: u32) -> Option<Post> {
        let update = self.updates[id as usize].update.as_ref()?;
        let call = Invocation::of(code[pc], context)?;
        let origin = Origin::bind(stage, code, rows, leaders, pc, call)?;
        if origin.site != update.site { return None }
        let receiver = origin.receiver;
        let producer = origin.producer;
        stage.watch(super::super::readers::Location::InitialFields(producer));
        let indexed = match update.element {
            Some(element) => Some(self.indexed(stage, origin, element)?),
            None => None,
        };
        Some(Post { receiver, producer, pc, id, indexed })
    }

    fn indexed(&self, stage: &Abstract, origin: Origin, element: Element) -> Option<Indexed> {
        if origin.producer != element.producer { return None }
        let object = match element.definition {
            super::leaf::Definition::Entry =>
                self.fresh[origin.producer as usize].as_ref()?.field(stage, origin.site, element.field)?,
            super::leaf::Definition::Assigned(value) => value,
        };
        if views::single(stage, object)? != element.store.site { return None }
        Some(Indexed { element, object, child: None })
    }
}

pub(in crate::staged) struct Post {
    receiver: Register,
    producer: u32,
    pc: usize,
    id: u32,
    indexed: Option<Indexed>,
}

impl Post {
    pub(in crate::staged) fn step(mut self, calls: &Calls, stage: &Abstract, ins: WideInstruction, row: &Snapshot, frame: &mut AbstractFrame) -> Option<Self> {
        if stage.escaped() || ins.returns_from_frame() { return None }
        if let Some(indexed) = &mut self.indexed
            && let Some((dst, value)) = indexed.read(stage, ins, row, self.receiver)? {
            frame.slots[dst.index()] = value;
            frame.present = None;
            return (dst != self.receiver).then_some(self)
        }
        let update = calls.updates[self.id as usize].update.as_ref()?;
        let initial = calls.fresh[self.producer as usize].as_ref();
        update.advance(stage, self.pc, self.receiver, ins, row, frame, initial)?;
        Some(self)
    }
}

impl Update {
    #[cold]
    fn advance(&self, stage: &Abstract, pc: usize, receiver: Register, ins: WideInstruction, row: &Snapshot,
        frame: &mut AbstractFrame, initial: Option<&super::super::fresh::Fresh>) -> Option<()> {
        if let Some(super::Effect::Field { atom, access: super::Access::Read(..), .. }) = row.effect {
            if let Some(value) = self.field(stage, atom, initial)
                && let Some(dst) = Store::returned(pc, self.site, atom, receiver, value).matches(stage, ins, row) {
                frame.slots[dst.index()] = value;
                frame.present = None;
                return (dst != receiver).then_some(())
            }
            if super::leaf::silent(stage, row) && !ins.written_registers().any(|reg| reg == receiver) { return Some(()) }
        }
        Store::preserves(receiver, stage, ins, row).then_some(())
    }
}

struct Indexed {
    element: Element,
    object: Slot,
    child: Option<Register>,
}

impl Indexed {
    fn read(&mut self, stage: &Abstract, ins: WideInstruction, row: &Snapshot, receiver: Register) -> Option<Option<(Register, Slot)>> {
        if let Some(dst) = self.element.projection(stage, ins, row, receiver) {
            self.child = Some(dst);
            return Some(Some((dst, self.object)))
        }
        let read = self.element.store.matches(stage, ins, row);
        if read.is_some() && ins.operand_b().register_index()? != self.child? { return None }
        self.child = self.child.filter(|&reg| Store::preserves(reg, stage, ins, row));
        Some(read.map(|dst| (dst, self.element.store.value)))
    }
}
