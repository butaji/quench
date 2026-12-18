//! A branch on a freshly read field can refine the receiver or a later read.
//! The proof is local to the edge. Heap cells stay shared.
use super::{AbstractFrame, Edge, Effect, Flow, Operation};
use crate::staged::abstract_frame::Access;
use crate::{Value, ValueType};
use crate::bytecode::{Atom, Register};
use crate::typed_ir::{Lattice, Type};

type Row = Operation<(), ()>;
const BOOLEAN: Type = Type::language(ValueType::Boolean);


impl crate::staged::Comparison {
    /// Polarity of equality for record operands. A language equality
    /// hook can equate different records unless the row excluded it.
    pub(in crate::staged) fn record_identity(self, effect: Option<Effect>) -> Option<bool> {
        match self {
            Self::Equality { strict: true, negated } => Some(negated),
            Self::ValueEquality { negated } if matches!(effect, Some(Effect::TableIdentity)) => Some(negated),
            _ => None,
        }
    }
}

impl AbstractFrame {
    /// Equality with a present record excludes absence. Inequality can
    /// mean a different record or nil, so it leaves both arms intact.
    /// Keep the tested register's sites, even for repeated allocations.
    pub(super) fn record_edge<W, P>(&mut self, row: Operation<W, P>) {
        let object = Type::language(ValueType::Object);
        let optional = |ty| ty == crate::staged::compare::OPTIONAL_RECORD;
        // Coercive truth excludes absence on the true edge. The false
        // edge can still carry a falsy host object.
        if let Operation::JumpIf { register, taken, truth: crate::staged::TruthRule::Coercive } = row
            && optional(self.slot(register).ty)
        {
            let yes = if taken { Edge::Target } else { Edge::Following };
            self.refine_copies(register, object, yes, optional);
            return;
        }
        let Operation::CompareJump { comparison, left, right, negate } = row else { return };
        let Some(negated) = comparison.record_identity(self.effect) else { return };
        let (Some(a), Some(b)) = (left.register_index(), right.register_index()) else { return };
        for (tested, witness) in [(a, b), (b, a)] {
            if optional(self.slot(tested).ty) && self.slot(witness).ty == object {
                let equal = if negate == negated { Edge::Target } else { Edge::Following };
                self.refine_copies(tested, object, equal, optional);
            }
        }
    }
}

struct Discriminant {
    receiver: Register,
    atom: Atom,
    taken: bool,
}

impl Row {
    /// Primitive numeric operands cannot invoke conversion hooks.
    pub(in crate::staged) fn numeric_test(self, ty: impl Fn(crate::bytecode::Operand) -> Option<Type>) -> bool {
        use crate::staged::Comparison;
        let Row::CompareJump {
            comparison: Comparison::Relation { .. } | Comparison::Equality { .. } | Comparison::ValueEquality { .. },
            left, right, ..
        } = self else { return false };
        [left, right].into_iter().all(|operand| ty(operand).is_some_and(|t| t.is_subtype(Type::NUMBER)))
    }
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
        Some((FieldKey { receiver, atom }, dst, base))
    }

    /// Adjacent rows in one block leave no opportunity for an intervening store.
    fn tested_read(&self, block: usize, frame: &AbstractFrame) -> Option<(FieldKey, Register)> {
        let range = &self.blocks.ranges[block];
        if range.len() < 2 { return None }
        let pc = range.end - 2;
        let effect = self.before.get(pc)?.as_ref()?.effect?;
        let (field, dst, base) = self.data_read(pc, effect)?;
        (field.receiver != dst && frame.slot(field.receiver) == base).then_some((field, dst))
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

/// A checked data read can be an integer leaf or an object with a
/// checked child. Only the object case may bind a path witness.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::staged) struct PresentField {
    root: FieldKey,
    fact: Checked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Checked {
    Integer(crate::typed_ir::IntRange),
    Object(Option<BoundRead>),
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
        let fact = match (self.fact, other.fact) {
            (Checked::Object(a), Checked::Object(b)) => Checked::Object(a.filter(|&c| Some(c) == b)),
            (a, b) if a == b => a,
            _ => return None,
        };
        Some(Self { root: self.root, fact })
    }
}

impl Flow<'_> {
    pub(super) fn present_field(
        &self, block: usize, out: &AbstractFrame, edge: &AbstractFrame,
    ) -> Option<PresentField> {
        if out.refinements.is_empty() { return None }
        let rows = &self.blocks.ranges[block];
        let test = rows.end - 1;
        if self.code[test].written_registers().next().is_some() { return None }
        // Either operand can carry the bound. Walk back only over plain data
        // reads, stopping before any possible conversion, call or store.
        for pc in (rows.start..test).rev() {
            let row = self.before.get(pc)?.as_ref()?;
            let effect = row.effect?;
            if let Some((field, dst, base)) = self.data_read(pc, effect) {
                if !self.plain_read(base, field.atom) { return None }
                if let Some(proof) = self.checked_read(rows.start..pc, test, field, dst, out, edge) {
                    return Some(proof);
                }
            } else {
                // A folded field load can still overwrite the temporary that
                // held the preceding read's receiver.
                let Row::GetField { base, lookup: crate::bytecode::FieldLookup::Atom { atom, .. }, .. } =
                    Row::decode(self.code[pc], self.context)? else { return None };
                if !matches!(effect, Effect::Constant(_))
                    || !self.plain_read(*row.slots.get(base.register_index()?.index())?, atom) { return None }
            }
            if pc + 1 == test && !Row::decode(self.code[test], self.context)?
                .numeric_test(|op| out.operand_slot(op).map(|slot| slot.ty)) { return None }
        }
        None
    }

    #[cfg_attr(not(stencil_build), cold, inline(never))]
    fn checked_read(
        &self, prefix: std::ops::Range<usize>, test: usize, field: FieldKey, dst: Register,
        out: &AbstractFrame, edge: &AbstractFrame,
    ) -> Option<PresentField> {
        let object = Type::language(ValueType::Object);
        let prior = out.slot(dst).ty;
        let refined = edge.slot(dst).ty;
        if prior == refined { return None }
        let read = prefix.end;
        let unchanged = |start, reg| !self.code[start..test].iter()
            .flat_map(|ins| ins.written_registers()).any(|w| w == reg);
        if !unchanged(read + 1, dst) { return None }
        let stable = |reg| unchanged(read, reg);
        if refined == object && prior.is_subtype(object.join(Type::NULLISH)) && stable(field.receiver) {
            return Some(PresentField { root: field, fact: Checked::Object(None) });
        }
        // Only transport an existing integer refinement. A machine double
        // with an integral payload does not prove Lua integer semantics.
        let range = refined.int_range()?;
        if !prior.is_int32() || !refined.is_subtype(prior) { return None }
        if let Some(pc) = prefix.last()
            && let Some(effect) = self.before[pc].as_ref().and_then(|row| row.effect)
            && let Some((root, via, base)) = self.data_read(pc, effect)
            && root.receiver != via && via == field.receiver && stable(root.receiver) && out.slot(root.receiver) == base
            // The guarded leaf's receiver is already a proven local object.
            // Rebind it only through a stable, adjacent data read.
            && self.plain_read(base, root.atom)
        {
            let child = BoundRead { atom: field.atom, range, via: stable(via).then_some(via) };
            return Some(PresentField { root, fact: Checked::Object(Some(child)) });
        }
        stable(field.receiver).then_some(PresentField { root: field, fact: Checked::Integer(range) })
    }

    fn plain_read(&self, base: super::Slot, atom: Atom) -> bool {
        self.stage.borrow_mut().plain_field_read(base, atom)
    }

    /// Preserve the receiver identity across silent rows only. Numeric
    /// relations cannot call a conversion hook. Loading a captured binding
    /// doesn't run the function it names. Calls and alias writes still kill it.
    pub(super) fn follow_read(
        &self, pc: usize, frame: &mut AbstractFrame, mut proof: PresentField,
    ) -> Option<PresentField> {
        use crate::bytecode::Op;
        let ins = self.code[pc];
        // A data read consumes its base before writing the destination.
        // It may spend the tested fact once even if it replaces the base.
        let mut replaced = false;
        for dst in ins.written_registers() {
            if dst == proof.root.receiver {
                if ins.op() != Op::GetField { return None }
                replaced = true;
            }
            if let Checked::Object(Some(bound)) = &mut proof.fact && bound.via == Some(dst) {
                bound.via = None;
            }
        }
        match ins.op() {
            Op::LoadCapture | Op::LoadEnvLocal if matches!(frame.effect, Some(Effect::Environment { write: false, .. })) =>
                return Some(proof),
            Op::JumpBinaryFalse => return Row::decode(ins, self.context)?
                .numeric_test(|operand| frame.operand_slot(operand).map(|slot| slot.ty)).then_some(proof),
            _ => {}
        }
        let (field, dst, base) = self.data_read(pc, frame.effect?)?;
        if replaced && (field != proof.root || dst != field.receiver) { return None }
        if !replaced && self.stage.borrow_mut().silent_host_read(base, field.atom) {
            return Some(proof);
        }
        if !self.plain_read(base, field.atom) { return None }
        let checked = match &mut proof.fact {
            Checked::Object(child) if field == proof.root => {
                frame.narrow(dst, Type::language(ValueType::Object));
                if let Some(bound) = child { bound.via = Some(dst); }
                None
            }
            Checked::Integer(range) if field == proof.root => Some(*range),
            Checked::Object(Some(bound))
                if bound.via == Some(field.receiver) && bound.atom == field.atom => Some(bound.range),
            _ => None,
        };
        if let Some(bound) = checked
            && let Some(current) = frame.slot(dst).ty.int_range()
            && let Some(range) = current.intersect(bound)
        {
            frame.narrow(dst, Type::int(range));
        }
        // The new receiver's fields have no proof, even when both
        // objects were allocated at the same site.
        (!replaced).then_some(proof)
    }
}
