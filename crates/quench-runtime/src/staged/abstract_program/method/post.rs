//! Carry private writes through the caller's normal edge.
//! All values still come from the same abstract interpreter rows used at retirement.
use super::{Abstract, Calls, DecodeContext, Element, Invocation, Origin, Register, Slot, Snapshot, Solved, Store, Update, WideInstruction, quiet, views};
use crate::staged::abstract_frame::AbstractFrame;
use crate::staged::program_set::ProgramSet;

impl Calls {
    pub(in crate::staged::abstract_program) fn summarize_update(&mut self, stage: &Abstract, set: &ProgramSet<'_>, id: usize, body: &Solved) {
        if !stage.closed() || set.programs().count() != 1 { return }
        let next = Self::receiver_update(stage, set, body);
        if self.updates[id] != next {
            self.updates[id] = next;
            self.wake_callers(id);
        }
    }

    #[cold]
    fn receiver_update(stage: &Abstract, set: &ProgramSet<'_>, body: &Solved) -> Option<Update> {
        let entry = body.entries.first()?.as_ref()?;
        if !entry.stored.iter().any(|s| matches!(s, super::Stored::Receiver(..))) { return None }
        let (program, _) = set.function(body.source);
        let quiet = quiet::Quiet::new(stage, program, set.context(body.source), &[]);
        Update::prove(stage, program, body, &quiet).filter(|u| u.element.is_some() || u.fields.single().is_none())
    }

    pub(in crate::staged) fn post(&self, stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, context: DecodeContext<'_>, id: u32) -> Option<Post> {
        let update = self.updates[id as usize].as_ref()?;
        let call = Invocation::of(code[pc], context)?;
        let origin = Origin::bind(stage, code, rows, leaders, pc, call)?;
        if origin.site != update.site { return None }
        let Some(element) = update.element else {
            return Some(Post(Kind::Fields { pc, receiver: origin.receiver, id }))
        };
        self.indexed_post(stage, pc, origin, update, element)
    }

    fn indexed_post(&self, stage: &Abstract, pc: usize, origin: Origin, update: &Update, element: Element) -> Option<Post> {
        if origin.producer != element.producer { return None }
        let object = match element.definition {
            super::leaf::Definition::Entry =>
                self.fresh[origin.producer as usize].as_ref()?.field(stage, origin.site, element.field)?,
            super::leaf::Definition::Assigned(value) => value,
        };
        if views::single(stage, object)? != element.store.site { return None }
        let (atom, value) = update.fields.single()?;
        let named = Store::returned(pc, update.site, atom, origin.receiver, value);
        Some(Post(Kind::Indexed(Indexed { receiver: origin.receiver, named, element, object, child: None })))
    }
}

pub(in crate::staged) struct Post(Kind);

enum Kind {
    Fields { pc: usize, receiver: Register, id: u32 },
    Indexed(Indexed),
}

impl Post {
    pub(in crate::staged) fn step(self, calls: &Calls, stage: &Abstract, ins: WideInstruction, row: &Snapshot, frame: &mut AbstractFrame) -> Option<Self> {
        match self.0 {
            Kind::Indexed(indexed) => indexed.step(stage, ins, row, frame).map(|state| Self(Kind::Indexed(state))),
            Kind::Fields { pc, receiver, id } => {
                let update = calls.updates[id as usize].as_ref()?;
                update.advance(stage, pc, receiver, ins, row, frame)?;
                Some(self)
            }
        }
    }
}

impl Update {
    #[cold]
    fn advance(&self, stage: &Abstract, pc: usize, receiver: Register, ins: WideInstruction, row: &Snapshot,
        frame: &mut AbstractFrame) -> Option<()> {
        if stage.escaped() || ins.returns_from_frame() { return None }
        if let Some(super::Effect::Field { atom, access: super::Access::Read(..), .. }) = row.effect {
            if let Some(value) = self.fields.get(atom)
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
    receiver: Register,
    named: Store,
    element: Element,
    object: Slot,
    child: Option<Register>,
}

impl Indexed {
    fn preserved(mut self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        if !Store::preserves(self.receiver, stage, ins, row) { return None }
        self.child = self.child.filter(|&reg| Store::preserves(reg, stage, ins, row));
        Some(self)
    }

    fn step(mut self, stage: &Abstract, ins: WideInstruction, row: &Snapshot, frame: &mut AbstractFrame) -> Option<Self> {
        if ins.returns_from_frame() || stage.escaped() { return None }
        let (dst, value) = if let Some(dst) = self.element.projection(stage, ins, row, self.receiver) {
            self.child = Some(dst);
            (dst, self.object)
        } else if let Some(dst) = self.named.matches(stage, ins, row) {
            (dst, self.named.value)
        } else if let Some(dst) = self.element.store.matches(stage, ins, row) {
            if ins.operand_b().register_index()? != self.child? { return None }
            (dst, self.element.store.value)
        } else {
            return self.preserved(stage, ins, row);
        };
        frame.slots[dst.index()] = value;
        frame.present = None;
        if dst == self.receiver { return None }
        if Some(dst) == self.child && value != self.object { self.child = None }
        Some(self)
    }
}
