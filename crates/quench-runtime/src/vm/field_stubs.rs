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
use super::shape_memo::shape_key_index;
use super::*;
use quench_rows::binding::spaces;
use quench_rows::depth_state::Zero;
use quench_rows::lifecycle::{self, AffectedFrames, Entry};
use quench_rows::memo::Memo;
use quench_rows::registry::Registry;
use quench_rows::residual::Certificate;
use quench_edge::ShapeId;
use quench_rows::{Dep, Dependencies, Stamp, binding::spaces};

/// Bits of an entry's index (`shape_key_index`).
const FIELD_STUB_BITS: u32 = 12;
/// Entries of the table once its first entry is recorded: 4096 of 20 bytes, 80 KiB for the VM,
/// none before a read reaches it.
const FIELD_STUB_ENTRIES: usize = 1 << FIELD_STUB_BITS;

/// One entry: a read of `atom` answered by `entry`, a field cache entry of exact shapes.
#[derive(Clone, Copy)]
struct FieldStub {
    atom: Atom,
    entry: FieldCache,
}

impl FieldStub {
    /// No object's exact shape is `NO_FIELD_RECEIVER` (`EMPTY_CACHE`), so no read matches it.
    const EMPTY: Self = Self {
        atom: Atom::from_raw(0),
        entry: EMPTY_CACHE,
    };
}

const _: () = assert!(std::mem::size_of::<FieldStub>() == 20);

/// The residue of one recorded entry in `FieldStubs::residents`: its table slot, and the receiver
/// shape its frame rests on.
#[derive(Clone, Copy)]
struct Resident {
    slot: u32,
    shape: ShapeId,
}

/// The table (`Specializations::stubs`): empty until its first entry, and `written` while any
/// entry may be recorded, so a clear of an untouched table writes nothing. `residents` maps
/// each recorded slot to the frame its entry rests on, enrolled on the receiver's shape.
#[derive(Default)]
pub(super) struct FieldStubs {
    entries: Box<[FieldStub]>,
    written: bool,
    residents: Memo<u32, Zero, Resident>,
}

impl FieldStubs {
    /// The entry recorded for a read of `atom` from a receiver of exact shape `shape`, if any.
    #[inline(always)]
    pub(super) fn get(&self, shape: ShapeId, atom: Atom) -> Option<FieldCache> {
        // An empty table has no entry at any index, so the probe needs no test of its own.
        let stub = self
            .entries
            .get(shape_key_index(shape, atom.raw(), FIELD_STUB_BITS))?;
        (stub.entry.receiver == shape.raw() && stub.atom == atom).then_some(stub.entry)
    }

    /// Records `entry` for reads of `atom`, in place of the entry its index held, enrolled as a
    /// reader of its receiver's shape. A refused enrollment records nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn insert(&mut self, registry: &mut Dependencies, atom: Atom, entry: FieldCache) {
        if self.entries.is_empty() {
            self.entries = vec![FieldStub::EMPTY; FIELD_STUB_ENTRIES].into_boxed_slice();
        }
        // The entry's receiver word is its exact shape's raw id (`FieldCache::own`).
        let shape = ShapeId::from_raw(entry.receiver);
        let slot = shape_key_index(shape, atom.raw(), FIELD_STUB_BITS) as u32;
        self.evict(registry, slot);
        let dependency = Dep::shape(shape);
        let stamp = Stamp { dependency, generation: registry.generation(dependency) };
        let residue = Resident { slot, shape };
        let Ok(resident) = lifecycle::publish(residue, Certificate::exact(), &[stamp], registry) else {
            return;
        };
        if let Some(stub) = self.entries.get_mut(slot as usize) {
            *stub = FieldStub { atom, entry };
            self.written = true;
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
        for (_, resident) in self.residents.follow(affected) {
            self.clear_slot(resident.slot);
        }
    }

    /// Drops every entry, keeping the table's memory, and frees the frames they rest on.
    pub(super) fn flush(&mut self, registry: &mut Dependencies) {
        if std::mem::take(&mut self.written) {
            self.entries.fill(FieldStub::EMPTY);
        }
        for resident in self.residents.drain() {
            release_resting(registry, &resident);
        }
    }

    /// Empties `slot` and frees the frame its resident holds, if one does.
    fn evict(&mut self, registry: &mut Dependencies, slot: u32) {
        let Some(old) = self.residents.remove(&slot) else {
            return;
        };
        self.clear_slot(slot);
        release_resting(registry, &old);
    }

    fn clear_slot(&mut self, slot: u32) {
        if let Some(stub) = self.entries.get_mut(slot as usize) {
            *stub = FieldStub::EMPTY;
        }
    }
}

/// Frees the frame of `resident` if it still rests on its receiver shape. A frame the registry
/// retired (a shape's departure, which evicts no entry of this table through it) is already
/// free, and its number may name another frame now, so only a frame still resting is released.
fn release_resting(registry: &mut Dependencies, resident: &Entry<Zero, Resident>) {
    let frame = resident.frame();
    if registry.resting_on(Dep::shape(resident.residual().shape)).any(|resting| resting == frame) {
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
    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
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
