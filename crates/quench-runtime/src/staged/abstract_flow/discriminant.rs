//! A branch on a freshly read field can refine the receiver or a later read.
//! The proof is local to the edge. Heap cells stay shared.
use super::{AbstractFrame, Edge, Effect, Flow, Operation};
use crate::staged::abstract_frame::Access;
use crate::{Value, ValueType};
use crate::bytecode::{Atom, Register};
use crate::typed_ir::{Lattice, Type};

type Row = Operation<(), ()>;
const BOOLEAN: Type = Type::language(ValueType::Boolean);


struct Discriminant {
    receiver: Register,
    atom: Atom,
    taken: bool,
}

impl Flow<'_> {
    fn data_read(&self, pc: usize, effect: Effect) -> Option<(PresentField, Register, super::Slot)> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = effect else {
            return None;
        };
        let Row::GetField { base: source, .. } = Row::decode(self.code[pc], self.context)? else {
            return None;
        };
        let receiver = source.register_index()?;
        (receiver != dst).then_some((PresentField { receiver, atom }, dst, base))
    }

    /// Adjacent rows in one block leave no opportunity for an intervening store.
    fn tested_read(&self, block: usize, frame: &AbstractFrame) -> Option<(PresentField, Register)> {
        let range = &self.blocks.ranges[block];
        if range.len() < 2 { return None }
        let pc = range.end - 2;
        let effect = self.before.get(pc)?.as_ref()?.effect?;
        let (field, dst, base) = self.data_read(pc, effect)?;
        (frame.slot(field.receiver) == base).then_some((field, dst))
    }

    fn discriminant(&self, block: usize, frame: &AbstractFrame) -> Option<Discriminant> {
        let (PresentField { receiver, atom }, dst) = self.tested_read(block, frame)?;
        let pc = self.blocks.ranges[block].end - 1;
        let Row::JumpIf { register, taken, .. } = Row::decode(self.code[pc], self.context)? else {
            return None;
        };
        if register != dst || frame.slots[dst.index()].ty != BOOLEAN {
            return None;
        }
        Some(Discriminant { receiver, atom, taken })
    }

    pub(super) fn narrow_receiver(&self, block: usize, edge: Edge, frame: &mut AbstractFrame) {
        let Some(Discriminant { receiver, atom, taken }) = self.discriminant(block, frame) else {
            return;
        };
        let slot = &mut frame.slots[receiver.index()];
        let expected = taken == (edge == Edge::Target);
        let mut stage = self.stage.borrow_mut();
        if stage.escaped() || !stage.closed() || stage.sites(slot.value).len() < 2 {
            return;
        }
        let mut sites = stage.sites(slot.value).to_vec();
        sites.retain(|&site| {
            let Some(tag) = stage.initialized_field(slot.value, site, atom, &frame.stored) else {
                return true;
            };
            tag.ty != BOOLEAN || tag.value.word.as_constant() != Some(Value::boolean(!expected).to_bits())
        });
        if !sites.is_empty() && sites.len() < stage.sites(slot.value).len() {
            stage.restrict_sites(&mut slot.value, &sites);
        }
    }
}

/// The same register must still designate the same receiver. A site by
/// itself does not identify a particular instance of a repeated allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::staged) struct PresentField {
    receiver: Register,
    atom: Atom,
}

impl Flow<'_> {
    pub(super) fn present_field(
        &self, block: usize, out: &AbstractFrame, edge: &AbstractFrame,
    ) -> Option<PresentField> {
        if out.refinements.is_empty() { return None }
        let (field, dst) = self.tested_read(block, out)?;
        let object = Type::language(ValueType::Object);
        let prior = out.slot(dst).ty;
        if edge.slot(dst).ty != object || prior == object || !prior.is_subtype(object.join(Type::NULLISH)) {
            return None;
        }
        let branch = self.code[self.blocks.ranges[block].end - 1];
        if branch.written_registers().next().is_some() { return None }
        self.plain_read(out.slot(field.receiver), field.atom).then_some(field)
    }

    fn plain_read(&self, base: super::Slot, atom: Atom) -> bool {
        let mut stage = self.stage.borrow_mut();
        if !stage.closed() { return false }
        if stage.local_records(base).is_none() { return false }
        let sites = stage.sites(base.value);
        sites.iter().all(|&site| stage.data_field(site, atom))
            && (sites.iter().all(|&site| stage.objects.definite.contains(&(site, atom)))
                || stage.hook_free_table(base))
    }

    /// Preserve the receiver identity across silent rows only. Numeric
    /// relations cannot call a conversion hook. Loading a captured binding
    /// doesn't run the function it names. Calls and alias writes still kill it.
    pub(super) fn follow_read(
        &self, pc: usize, frame: &mut AbstractFrame, proof: PresentField,
    ) -> Option<PresentField> {
        use crate::bytecode::Op;
        use crate::staged::Comparison;
        let ins = self.code[pc];
        if ins.written_registers().any(|dst| dst == proof.receiver) { return None }
        match ins.op() {
            Op::LoadCapture if matches!(frame.effect, Some(Effect::Environment { write: false, .. })) =>
                return Some(proof),
            Op::JumpBinaryFalse => {
                let Row::CompareJump { comparison: Comparison::Relation { .. }, left, right, .. } =
                    Row::decode(ins, self.context)? else { return None };
                return [left, right].into_iter().all(|operand| {
                    frame.operand_slot(operand).is_some_and(|slot| slot.ty.is_subtype(Type::NUMBER))
                }).then_some(proof);
            }
            _ => {}
        }
        let (field, dst, base) = self.data_read(pc, frame.effect?)?;
        if !self.plain_read(base, field.atom) { return None }
        if field == proof {
            frame.narrow(dst, Type::language(ValueType::Object));
        }
        Some(proof)
    }
}
