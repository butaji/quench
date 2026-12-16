//! A branch on a freshly read Boolean field excludes incompatible record sites.
//! Only the receiver on that edge changes. Its heap cells stay shared.
use super::{AbstractFrame, Edge, Effect, Flow, Operation};
use crate::staged::abstract_frame::Access;
use crate::{Value, ValueType};
use crate::bytecode::{Atom, Register};
use crate::typed_ir::Type;

type Row = Operation<(), ()>;
const BOOLEAN: Type = Type::language(ValueType::Boolean);


struct Discriminant {
    receiver: Register,
    atom: Atom,
    taken: bool,
}

impl Flow<'_> {
    /// Adjacent rows in one block leave no opportunity for an intervening store.
    fn discriminant(&self, block: usize, frame: &AbstractFrame) -> Option<Discriminant> {
        let range = &self.blocks.ranges[block];
        if range.len() < 2 {
            return None;
        }
        let pc = range.end - 2;
        let row = self.before.get(pc)?.as_ref()?;
        let Effect::Field { base, atom, access: Access::Read(dst, None) } = row.effect? else {
            return None;
        };
        let Row::JumpIf { register, taken, .. } = Row::decode(self.code[pc + 1], self.context)? else {
            return None;
        };
        if register != dst || frame.slots[dst.index()].ty != BOOLEAN {
            return None;
        }
        let Row::GetField { base: source, .. } = Row::decode(self.code[pc], self.context)? else {
            return None;
        };
        let receiver = source.register_index()?;
        (receiver != dst && frame.slots[receiver.index()] == base)
            .then_some(Discriminant { receiver, atom, taken })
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
