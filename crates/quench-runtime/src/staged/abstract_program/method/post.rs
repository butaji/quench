//! Carry the method's two distinct writes through the caller's normal edge.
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
        Update::prove(stage, program, body, &quiet).filter(|update| update.element.is_some())
    }

    pub(in crate::staged) fn post(&self, stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, context: DecodeContext<'_>, id: u32) -> Option<Post> {
        let update = self.updates[id as usize].as_ref()?;
        let element = update.element?;
        let call = Invocation::of(code[pc], context)?;
        let origin = Origin::bind(stage, code, rows, leaders, pc, call)?;
        if origin.producer != element.producer || origin.site != update.site { return None }
        let fresh = self.fresh[origin.producer as usize].as_ref()?;
        let object = fresh.field(stage, origin.site, element.field)?;
        if views::single(stage, object)? != element.store.site { return None }
        let (atom, value) = update.fields.single()?;
        let named = Store::returned(pc, update.site, atom, origin.receiver, value);
        Some(Post { receiver: origin.receiver, named, element, object, child: None })
    }
}

pub(in crate::staged) struct Post {
    receiver: Register,
    named: Store,
    element: Element,
    object: Slot,
    child: Option<Register>,
}

impl Post {
    fn preserved(mut self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        if !Store::preserves(self.receiver, stage, ins, row) { return None }
        self.child = self.child.filter(|&reg| Store::preserves(reg, stage, ins, row));
        Some(self)
    }

    pub(in crate::staged) fn step(mut self, stage: &Abstract, ins: WideInstruction, row: &Snapshot, frame: &mut AbstractFrame) -> Option<Self> {
        if ins.returns_from_frame() || stage.escaped() { return None }
        let (dst, value) = if let Some(dst) = self.named.matches(stage, ins, row) {
            (dst, self.named.value)
        } else if let Some(dst) = self.element.projection(stage, ins, row, self.receiver) {
            self.child = Some(dst);
            (dst, self.object)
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
