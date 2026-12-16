//! The megamorphic read stub cache: one table for the whole VM, direct-mapped by receiver
//! shape and name, that answers a read past a site's inline entries with one probe
//! (`Vm::megamorphic_field_entry_hit`), as V8's megamorphic stub cache does. A site's own
//! hashed entries (`FieldCacheSet::overflow`) stay the authority: an entry here is a copy of
//! one that answered a read of the same name, so it states only what a shape proves (an own
//! data slot of the receiver's exact shape, or the receiver's lack of the name with a data
//! slot of its immediate prototype's exact shape), which holds at every site that reads that
//! name, and sites that read one name from many shapes (an AST walk's `node.type`) share it.
//!
//! The table is owned by `Specializations`. Each entry is a reader of its receiver's shape
//! (`Dep::shape`) in the one registry, so a shape's retirement evicts the entries that rested
//! on it; any other retirement, and a program reset, clears the whole table.

use super::object::PolymorphicHit;
use super::shape_memo::{ShapeKeyIndex, ShapeMemo};
use super::*;
use quench_rows::binding::spaces;
use quench_rows::depth_state::Zero;
use quench_rows::lifecycle::{self, AffectedFrames, Entry};
use quench_rows::memo::Memo;
use quench_rows::registry::Registry;
use quench_rows::residual::Certificate;
use quench_edge::ShapeId;
use quench_rows::{Dep, Dependencies, Stamp};

/// Entries of the table (`ShapeKeyIndex` places each pair among them): 4096, mapped on the first record.
const FIELD_STUB_ENTRIES: usize = 1 << 12;

/// The table (`Specializations::stubs`) and `residents`, which maps each recorded slot to the receiver shape its frame
/// rests on, enrolled on that shape.
#[derive(Default)]
pub(super) struct FieldStubs {
    table: ShapeMemo<Atom, FieldCache, FIELD_STUB_ENTRIES, ShapeKeyIndex>,
    residents: Memo<u32, Zero, ShapeId>,
}

impl FieldStubs {
    /// The entry recorded for a read of `atom` from a receiver of exact shape `shape`, if any.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get(&self, shape: ShapeId, atom: Atom) -> Option<FieldCache> {
        self.table.get(shape, atom)
    }

    /// Records `entry` for reads of `atom`, in place of the entry its index held, enrolled as a
    /// reader of its receiver's shape. A refused enrollment records nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn insert(&mut self, registry: &mut Dependencies, atom: Atom, entry: FieldCache) {
        // The entry's receiver word is its exact shape's raw id (`FieldCache::own`).
        let shape = ShapeId::from_raw(entry.receiver);
        let dependency = Dep::shape(shape);
        let stamp = Stamp { dependency, generation: registry.generation(dependency) };
        let Ok(resident) = lifecycle::publish(shape, Certificate::exact(), &[stamp], registry) else {
            return;
        };
        let slot = self.table.record(shape, atom, entry) as u32;
        // The record replaced the slot's entry, so the frame that entry rested on is freed.
        if let Some(old) = self.residents.remove(&slot) {
            release_resting(registry, &old);
        }
        self.residents.insert(slot, resident);
    }

    /// Retires the entries resting on `affected`'s dependency, already retired in the registry
    /// (`Specializations::retire`). A shape's retirement evicts the entries it rested on; any
    /// other dependency clears the table, since a holder's descriptors do not move its shape.
    pub(super) fn retire(&mut self, registry: &mut Dependencies, affected: &AffectedFrames) {
        if affected.dependency.space() != spaces::SHAPE {
            return self.flush(registry);
        }
        for (slot, _) in self.residents.follow(affected) {
            self.table.clear_at(slot as usize);
        }
    }

    /// Drops every entry, keeping the table's memory, and frees the frames they rest on.
    pub(super) fn flush(&mut self, registry: &mut Dependencies) {
        self.table.clear();
        for resident in self.residents.drain() {
            release_resting(registry, &resident);
        }
    }
}

/// Frees the frame of `resident` if it still rests on its receiver shape. A frame the registry
/// retired (a shape's departure, which evicts no entry of this table through it) is already
/// free, and its number may name another frame now, so only a frame still resting is released.
fn release_resting(registry: &mut Dependencies, resident: &Entry<Zero, ShapeId>) {
    let frame = resident.frame();
    if registry.resting_on(Dep::shape(*resident.residual())).any(|resting| resting == frame) {
        registry.release(frame);
    }
}

impl Vm {
    /// `polymorphic_field_entry_hit` of a read of `atom` at `site` behind the stub cache: an
    /// entry recorded for the receiver's exact shape and `atom` answers first, with one probe
    /// (`field_stub_hit`); any other read takes the site's entries, inline or hashed, whose own
    /// or prototype hit is recorded for the reads that follow, this site's or another reading
    /// `atom`. A private name is never recorded: its key is the class's brand too, which a
    /// shape and an atom do not name.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn megamorphic_field_entry_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<(Value, PolymorphicHit)> {
        if let Some(hit) = self.field_stub_hit(object, atom) {
            return Some(hit);
        }
        let (value, hit) = self.polymorphic_field_entry_hit(p, object, site)?;
        if let PolymorphicHit::Own { entry, .. } | PolymorphicHit::Holder(entry) = hit
            && !self.is_private_name(atom)
        {
            self.specializations().borrow_mut().record_field_stub(atom, entry);
        }
        Some((value, hit))
    }

    /// `megamorphic_field_entry_hit`'s value alone.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn megamorphic_field_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        site: u16,
    ) -> Option<Value> {
        self.megamorphic_field_entry_hit(p, object, atom, site)
            .map(|(value, _)| value)
    }

    /// The value the stub cache's entry for a read of `atom` from the record object `object`
    /// proves, with that entry: its own data slot where the entry names no holder, else that of
    /// its immediate prototype, which must be a record of the entry's holder shape. `None`
    /// where no entry of the receiver's exact shape and `atom` is recorded or the prototype
    /// differs.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn field_stub_hit(&mut self, object: Value, atom: Atom) -> Option<(Value, PolymorphicHit)> {
        let receiver = self.heap.record_object_value(object)?;
        let entry = self
            .specializations()
            .borrow()
            .stubs
            .get(receiver.exact_shape(), atom)?;
        if entry.holder == NO_FIELD_HOLDER {
            // SAFETY: the entry is a copy of a site's own entry for this exact shape (`insert`),
            // which matches only outside dictionary storage and names a data slot the shape
            // holds, as for `cached_field_hit`.
            let value = unsafe {
                self.heap
                    .property_get_flat(receiver, entry.slot.index())
            };
            return Some((value, PolymorphicHit::own(receiver, entry.slot)));
        }
        let holder = self.heap.record_prototype(receiver)?;
        if holder.exact_shape() != ShapeId::from_raw(entry.holder) {
            return None;
        }
        // SAFETY: as for a site's prototype entry (`polymorphic_field_entries_hit`): the
        // receiver's exact shape lacks the name and the holder's exact shape holds a data
        // property at the slot.
        let value = unsafe {
            self.heap
                .holder_property_get_flat(holder, entry.slot.index())
        };
        Some((value, PolymorphicHit::Holder(entry)))
    }
}
