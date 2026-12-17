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
    fn data_read(&self, pc: usize, effect: Effect) -> Option<(FieldKey, Register, super::Slot)> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = effect else {
            return None;
        };
        let Row::GetField { base: source, .. } = Row::decode(self.code[pc], self.context)? else {
            return None;
        };
        let receiver = source.register_index()?;
        (receiver != dst).then_some((FieldKey { receiver, atom }, dst, base))
    }

    /// Adjacent rows in one block leave no opportunity for an intervening store.
    fn tested_read(&self, block: usize, frame: &AbstractFrame) -> Option<(FieldKey, Register)> {
        let range = &self.blocks.ranges[block];
        if range.len() < 2 { return None }
        let pc = range.end - 2;
        let effect = self.before.get(pc)?.as_ref()?.effect?;
        let (field, dst, base) = self.data_read(pc, effect)?;
        (frame.slot(field.receiver) == base).then_some((field, dst))
    }

    fn discriminant(&self, block: usize, frame: &AbstractFrame) -> Option<Discriminant> {
        let (FieldKey { receiver, atom }, dst) = self.tested_read(block, frame)?;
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
struct FieldKey {
    receiver: Register,
    atom: Atom,
}

/// On a checked edge the root is an object. A numeric guard can also
/// constrain one of its own fields. The child register is a temporary
/// witness to the path, never an allocation-site identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::staged) struct PresentField {
    root: FieldKey,
    child: Option<BoundRead>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct BoundRead {
    atom: Atom,
    range: crate::typed_ir::IntRange,
    via: Option<Register>,
}

impl PresentField {
    /// Joins can retain the checked root even if only one arm tested a child.
    pub(in crate::staged) fn intersect(self, other: Option<Self>) -> Option<Self> {
        let other = other.filter(|rhs| rhs.root == self.root)?;
        Some(Self { root: self.root, child: self.child.filter(|&c| Some(c) == other.child) })
    }
}

impl Flow<'_> {
    pub(super) fn present_field(
        &self, block: usize, out: &AbstractFrame, edge: &AbstractFrame,
    ) -> Option<PresentField> {
        if out.refinements.is_empty() { return None }
        let (field, dst) = self.tested_read(block, out)?;
        let rows = &self.blocks.ranges[block];
        if self.code[rows.end - 1].written_registers().next().is_some()
            || !self.plain_read(out.slot(field.receiver), field.atom) { return None }
        let object = Type::language(ValueType::Object);
        let prior = out.slot(dst).ty;
        let refined = edge.slot(dst).ty;
        if prior == refined { return None }
        if refined == object && prior.is_subtype(object.join(Type::NULLISH)) {
            return Some(PresentField { root: field, child: None });
        }
        // Only transport an existing integer refinement. A machine double
        // with an integral payload does not prove Lua integer semantics.
        let range = refined.int_range()?;
        if !prior.is_int32() || !refined.is_subtype(prior) || rows.len() < 3 { return None }
        let proof = out.present?;
        let pc = rows.end - 3;
        let (root, via, base) = self.data_read(pc, self.before[pc].as_ref()?.effect?)?;
        if root != proof.root || via != field.receiver || out.slot(root.receiver) != base { return None }
        let child = BoundRead { atom: field.atom, range, via: Some(via) };
        Some(PresentField { root, child: Some(child) })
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
        &self, pc: usize, frame: &mut AbstractFrame, mut proof: PresentField,
    ) -> Option<PresentField> {
        use crate::bytecode::Op;
        use crate::staged::Comparison;
        let ins = self.code[pc];
        for dst in ins.written_registers() {
            if dst == proof.root.receiver { return None }
            if let Some(bound) = &mut proof.child && bound.via == Some(dst) {
                bound.via = None;
            }
        }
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
        if field == proof.root {
            frame.narrow(dst, Type::language(ValueType::Object));
            if let Some(bound) = &mut proof.child { bound.via = Some(dst); }
        } else if let Some(bound) = proof.child
            && bound.via == Some(field.receiver) && bound.atom == field.atom
            && let Some(current) = frame.slot(dst).ty.int_range()
            && let Some(range) = current.intersect(bound.range)
        {
            frame.narrow(dst, Type::int(range));
        }
        Some(proof)
    }
}
