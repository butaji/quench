//! A straight-line execution can keep one exact fact per initialized
//! element. Transfer still runs through the ordinary allocation, field
//! and element rows. Each visit allocates a distinct scratch record.
use super::*;
use crate::staged::Allocation;
use crate::staged::abstract_objects::{Position, undefined};
use crate::staged::abstract_program::views::single;

/// Bound the temporary record arena independently of scalar row cost.
const RECORD_BUDGET: usize = 1 << 13;

#[derive(Default)]
pub(super) struct Store {
    pub(super) visited: crate::bitset::BitSet,
    pub(super) writes: crate::bitset::BitSet,
    /// Only a fresh writable record owns an element vector. Captured
    /// mirrors and descriptors have no storage in this arena.
    records: Vec<Option<Vec<Slot>>>,
    slots: usize,
    read: Option<(Register, Slot)>,
}

impl Store {
    /// Numeric keys and named fields share one table identity. Only
    /// fresh typed tables without delegation have private indexed slots.
    fn indexed<'a>(
        records: &'a mut [Option<Vec<Slot>>],
        stage: &Abstract,
        site: Site,
    ) -> Option<&'a mut Vec<Slot>> {
        if !stage.typed_table(site) || stage.objects.links.contains_key(&site) {
            return None;
        }
        records.get_mut(site as usize)?.as_mut()
    }

    fn element(&mut self, stage: &Abstract, base: Slot, key: Slot) -> Option<&mut Slot> {
        let index = singleton(key)?.checked_sub(1)? as usize;
        let elements = Self::indexed(&mut self.records, stage, single(stage, base)?)?;
        if index >= elements.len() {
            // Lua permits a first write beyond the current border. Never
            // charge a sparse guest index to an unbounded host allocation.
            let added = index + 1 - elements.len();
            if added > RECORD_BUDGET - self.slots {
                return None;
            }
            self.slots += added;
            elements.resize(index + 1, undefined());
        }
        elements.get_mut(index)
    }

    pub(super) fn put(&mut self, stage: &Abstract, [target, key, value]: [Slot; 3]) -> Option<()> {
        let value = self.local(stage, value)?;
        *self.element(stage, target, key)? = value;
        Some(())
    }

    /// The aggregate element cell may include absent entries. This
    /// exact key on a fresh table has one stronger reaching definition.
    pub(super) fn refine(&mut self, frame: &mut AbstractFrame) {
        if let Some((register, slot)) = self.read.take() {
            frame.slots[(register).index()] = slot;
        }
    }

    fn local(&self, stage: &Abstract, value: Slot) -> Option<Slot> {
        if value.ty.is_subtype(Type::IMMEDIATE) {
            return Some(value);
        }
        let site = single(stage, value)?;
        self.record(site).then_some(value)
    }

    #[cold]
    fn define(&mut self, stage: &mut Abstract, array: Slot, index: u32, value: Slot) -> Option<()> {
        let site = single(stage, array)?;
        let Allocation::Array {
            length,
            one_based: true,
            ..
        } = stage.allocation(site)
        else {
            return None;
        };
        let value = self.local(stage, value)?;
        let elements = Self::indexed(&mut self.records, stage, site)?;
        if self.slots == RECORD_BUDGET || index >= length || index as usize != elements.len() {
            return None;
        }
        elements.push(value);
        self.slots += 1;
        if index + 1 == length && elements.iter().all(|v| !Type::UNDEFINED.is_subtype(v.ty)) {
            stage.made_dense(array, length);
        }
        Some(())
    }

    pub(super) fn next(stage: &Abstract) -> Option<u32> {
        let next = stage.sites.len();
        (next < RECORD_BUDGET).then_some(next as u32)
    }

    /// A decided path visits a source allocation many times. Assign
    /// its next identity in the scratch arena at the allocation edge.
    #[cold]
    pub(super) fn fresh(
        &mut self,
        stage: &Abstract,
        frame: &mut AbstractFrame,
        allocation: Allocation,
    ) -> Option<()> {
        let next = Self::next(stage)?;
        match allocation {
            Allocation::Array {
                one_based: true, ..
            } => self.reserve(next),
            Allocation::ObjectLiteral { window, .. }
                if (0..window.count)
                    .all(|i| self.local(stage, frame.slot(window.base.offset(i))).is_some()) =>
            {
                self.reserve(next);
            }
            Allocation::ObjectLiteral { window, .. } if window.count == 1 => {
                let parent = single(stage, frame.slot(window.base))?;
                if !matches!(stage.allocation(parent), Allocation::ObjectLiteral { .. }) {
                    return None;
                }
            }
            Allocation::ObjectPair { first, second, .. } => {
                self.local(stage, frame.slot(first))?;
                self.local(stage, frame.slot(second))?;
                self.reserve(next);
            }
            _ => return None,
        }
        frame.at.1 = next;
        Some(())
    }

    #[cold]
    fn reserve(&mut self, next: Site) {
        self.records.resize_with(next as usize, || None);
        self.records.push(Some(Vec::new()));
    }

    pub(super) fn record(&self, site: Site) -> bool {
        self.records.get(site as usize).is_some_and(Option::is_some)
    }

    fn store_field(
        &mut self,
        stage: &mut Abstract,
        object: Slot,
        atom: crate::bytecode::Atom,
        value: Slot,
    ) -> Option<()> {
        let site = single(stage, object)?;
        if !matches!(stage.sites[site as usize].0, Position::Allocation(..)) {
            return None;
        }
        match stage.allocation(site) {
            Allocation::Empty => {
                self.writes.insert_growing(atom.index());
            }
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
                if self.record(site) => {}
            _ => return None,
        }
        let stored = self.local(stage, value)?;
        // One receiver on one decided path. A strong update is
        // not growth at a join and must never trigger widening.
        stage.objects.cells.insert((site, atom), stored);
        stage.definite_fields(object, &[atom]);
        Some(())
    }

    pub(super) fn field(
        &mut self,
        stage: &mut Abstract,
        frame: &AbstractFrame,
        row: &Row,
        atom: crate::bytecode::Atom,
    ) -> Option<()> {
        let base = match *row {
            Row::GetField { base, .. } => frame.slot(base.register_index()?),
            Row::SetField {
                base: Some(base),
                value,
                ..
            } => {
                return self.store_field(stage, frame.slot(base), atom, frame.slot(value));
            }
            _ => return None,
        };
        // A field inherited from the caller has no known contents here.
        // A direct call can still use the original solver's target proof.
        let site = single(stage, base)?;
        stage.objects.cells.entry((site, atom)).or_insert(Slot::ANY);
        Some(())
    }

    /// A dense private array has one border. Holes and links leave
    /// the ordinary length operation in place.
    #[cold]
    fn length(&mut self, stage: &Abstract, array: Slot, destination: Register) -> Option<()> {
        let elements = Self::indexed(&mut self.records, stage, single(stage, array)?)?;
        if elements.iter().any(|v| Type::UNDEFINED.is_subtype(v.ty)) {
            return None;
        }
        let length = i32::try_from(elements.len()).ok()?;
        self.read = Some((destination, Slot::of_ints(IntRange::singleton(length))));
        Some(())
    }

    pub(super) fn prepare(
        &mut self,
        stage: &mut Abstract,
        frame: &AbstractFrame,
        row: &Row,
    ) -> Option<()> {
        let slot = |r| frame.slot(r);
        match *row {
            Row::Unary {
                destination,
                source,
                operator: crate::bytecode::UNARY_OP_SEQUENCE_LENGTH,
            } => self.length(stage, slot(source), destination),
            Row::DefineElement {
                array,
                index,
                value,
            } => self.define(stage, slot(array), index, slot(value)),
            Row::ElementWrite {
                base, key, value, ..
            } => self.put(stage, [base, key, value].map(slot)),
            Row::ElementRead {
                base,
                key,
                destination,
            } => {
                let cell = *self.element(stage, slot(base), frame.operand_slot(key)?)?;
                self.read = Some((destination, cell));
                Some(())
            }
            _ => None,
        }
    }
}
