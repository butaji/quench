//! The reads `GetField` records keep as their hints beside the site caches: a prototype's
//! method (`HolderHint`) and a getter's own-field return (`GetterHint`).
use quench_edge::ShapeId;

use super::*;
#[cfg(any(test, feature = "test-support"))]
use crate::staged::holder::concrete_own_constant_read;
use crate::vm::cache_dependents::{HeldCache, hold_values};

/// A `GetField` record's read of `atom` that a receiver's immediate prototype answered
/// (`Vm::holder_hint_hit`, `Vm::string_hint_hit`): a receiver whose whole auxiliary word, exact
/// shape and storage form, is `receiver` (`Object::hint_layout`), which lacks the name
/// (`NO_FIELD_RECEIVER` for a string primitive, whose own names a site that reads
/// `String.prototype` does not read), whose prototype is `holder`, read `value`. The hint is
/// held on the holder's values (`hold_values`), so a change to them empties it at the write:
/// the holder is the receiver's immediate prototype, so no other prototype stands between them.
pub(super) struct HolderHint {
    /// The receiver's header words (`Object::guard_word`): its shape and storage form with
    /// its prototype link, `holder`'s.
    pub(super) guard: u64,
    pub(super) atom: Atom,
    pub(super) holder: Value,
    /// The own field's name the hint answers for (`own_constant_hint_hit` tests it).
    pub(super) atom: Atom,
    pub(super) value: Value,
    /// The holder's exact shape when the hint was taken: the dependency (`Dep::prototype`) the site
    /// that installs the hint rests on, so a write to that shape retires the hint's record.
    pub(super) shape: ShapeId,
}

impl<T: 'static> Hint<T> {
    pub(super) fn hold(guard: u64, atom: Atom, holder: Value, value: T, shape: ShapeId) -> Option<HeldCache<Self>> {
        let hint = Self { guard, atom, holder, value, shape };
        HeldCache::hold(hint, |dependent| hold_values(dependent, shape))
    }

    fn dependency(&self) -> quench_rows::Dep {
        quench_rows::Dep::prototype(self.shape.raw())
    }
}

/// Refill the record's slot, or append only while its index fits the site.
pub(super) fn place<T>(table: &mut Vec<T>, owned: Option<u16>, entry: T, limit: u16) -> Option<u16> {
    if let Some(index) = owned.filter(|&index| usize::from(index) < table.len()) {
        table[usize::from(index)] = entry;
        return Some(index);
    }
    let index = u16::try_from(table.len()).ok().filter(|&index| index < limit)?;
    table.push(entry);
    Some(index)
}

/// How many times a record's `Hint<u16>` is made again before its site is left to the general
/// read: a site that keeps meeting receivers of other shapes gains nothing from a hint.
const GETTER_HINT_REMAKES: u8 = 2;

/// A `GetField` record's read whose getter, on the immediate prototype, returns an own field of
/// the receiver (`return this.field`), held as for a `HolderHint`.
pub(super) struct GetterHint {
    /// The holder's exact shape when the hint was taken (`HolderHint::shape`).
    pub(super) shape: ShapeId,
}

/// A getter hint's entry in its record's table. `remakes` counts the times the record made its
/// hint again; it outlives the hint, which a write empties, so the record's makes are counted
/// across the hint's retirements.
pub(super) struct GetterSlot {
    remakes: u8,
    hint: HeldCache<GetterHint>,
}

/// The hints of every `GetField` record, by index within their kind.
#[derive(Default)]
pub(super) struct PrototypeHints {
    pub(super) holder: Vec<HeldCache<Hint<Value>>>,
    pub(super) getter: Vec<GetterSlot>,
    /// Own constants (`Vm::own_constant_hint_hit`): a `Hint<Value>` whose holder is the receiver
    /// itself and whose guard is its record's address.
    pub(super) own: Vec<HeldCache<Hint<Value>>>,
    /// First direct receiver per program field site. Views of the same site share
    /// evidence. A value is folded only under the resulting hint's own guard and hold.
    pub(super) probes: site_table::CacheSiteTable<u32>,
}

// A zero-filled CacheSiteTable<u32> decodes to u32::MAX. Reserve its neighbor
// for refusal. An object whose index would collide stays on the ordinary row.
const UNSEEN: u32 = u32::MAX;
const REFUSED: u32 = UNSEEN - 1;

/// The next specialization after a register's own-field hit.
pub enum OwnConstantProbe {
    ObserveAgain,
    Constant(u16),
    Ordinary,
}

impl PrototypeHints {
    pub(super) fn clear(&mut self) {
        self.holder.clear();
        self.getter.clear();
        self.own.clear();
        self.probes.clear();
    }
}

}

/// `read` of the held hint at `index` of `hints`, while it is held.
pub(super) fn read_hint<R>(
    hints: &[HeldCache<HolderHint>],
    index: u16,
    read: impl FnOnce(&HolderHint) -> Option<R>,
) -> Option<R> {
    hints.get(usize::from(index))?.with(read).flatten()
}

/// `read` of the getter hint at `index` of `getters`, while it is held.
fn read_getter<R>(
    getters: &[GetterSlot],
    index: u16,
    read: impl FnOnce(&GetterHint) -> Option<R>,
) -> Option<R> {
    getters.get(usize::from(index))?.hint.with(read).flatten()
}

impl Vm {
    /// Makes the getter of the immediate prototype of the direct object `object` a record's hint:
    /// in place of `owned`, the hint the record holds, else as a new one, its index below `limit`.
    /// `None` once the record has made its hint again too often, or for another receiver. The
    /// prototype is marked first, so a change to its values empties the hint.
    pub fn hold_getter_hint(
        &mut self,
        owned: Option<u16>,
        object: Value,
        limit: u16,
    ) -> Option<u16> {
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        let prototype = receiver.proto();
        let getters = &self.field.holder_hints.getter;
        let owned = owned.filter(|&index| usize::from(index) < getters.len());
        let remakes = owned.map_or(0, |index| getters[usize::from(index)].remakes + 1);
        if remakes > GETTER_HINT_REMAKES {
            return None;
        }
        self.heap.mark_prototype(prototype);
        let shape = self.heap.object(prototype)?.exact_shape();
        let hint = GetterHint { shape };
        let hint = HeldCache::hold(hint, |dependent| hold_values(dependent, shape))?;
        self.place_getter_hint(owned, GetterSlot { remakes, hint }, limit)
    }

    /// Stores `slot` in the getter hint `owned` of its record, else as a new getter hint below `limit`.
    fn place_getter_hint(&mut self, owned: Option<u16>, slot: GetterSlot, limit: u16) -> Option<u16> {
        if let Some(index) = owned {
            self.field.holder_hints.getter[usize::from(index)] = slot;
            return Some(index);
        }
        let index = u16::try_from(self.field.holder_hints.getter.len())
            .ok()
            .filter(|&index| index < limit)?;
        self.field.holder_hints.getter.push(slot);
        Some(index)
    }
}

impl Vm {
    /// The dependency of holder (or string or number) hint `index`: its holder's shape when the hint was taken.
    pub fn holder_hint_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        read_hint(&self.field.holder_hints.holder, index, |hint| {
            Some(quench_rows::Dep::prototype(hint.shape.raw()))
        })
    }

    /// The dependency of own-constant hint `index`: the hinted object's shape when the hint was taken.
    pub fn own_constant_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        read_hint(&self.field.holder_hints.own, index, |hint| {
            Some(quench_rows::Dep::prototype(hint.shape.raw()))
        })
    }

    /// The dependency of getter hint `index`: its holder's shape when the hint was taken.
    pub fn getter_hint_dependency(&self, index: u16) -> Option<quench_rows::Dep> {
        read_getter(&self.field.holder_hints.getter, index, |hint| {
            Some(quench_rows::Dep::prototype(hint.shape.raw()))
        })
    }

    /// What the own-constant hint `index` answers for a read of `atom` from the direct object
    /// `object`: the value the hint recorded, for the hinted object itself. A write to its values
    /// empties the hint (`hold_values`), so none is tested here. `None` for any other receiver or name.
    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(super) fn own_constant_hint_hit(
        &self,
        index: u16,
        atom: Atom,
        object: Value,
    ) -> Option<Value> {
        let receiver = self.heap.object_record_by_id(object.direct_object_index()?);
        read_hint(&self.field.holder_hints.own, index, |hint| {
            (hint.atom == atom)
                .then(|| concrete_own_constant_read(receiver, hint.guard, hint.value))
                .flatten()
        })
    }

    /// Makes `value`, the own field `atom` of the direct object `object` that a site keeps
    /// reading from that one object, a record's own-constant hint: in place of `owned`, else as
    /// a new one below `limit`. The object is marked (`Heap::mark_own_constant`), so a write to
    /// any of its values or a change of its layout empties the hint and clears the mark; a
    /// site whose hint retired should not make one again (the object is written after all).
    #[quench_macros::test_visible]
    pub(super) fn hold_own_constant_hint(
        &mut self,
        owned: Option<u16>,
        atom: Atom,
        object: Value,
        value: Value,
        limit: u16,
    ) -> Option<u16> {
        self.heap.mark_own_constant(object)?;
        let record = self.heap.object_record_by_id(object.direct_object_index()?);
        let (guard, shape) = (
            record as *const crate::heap::Object as u64,
            record.exact_shape(),
        );
        let hint = HolderHint {
            guard,
            holder: object,
            atom,
            value,
            shape,
        };
        let held = HeldCache::hold(hint, |dependent| hold_values(dependent, shape))?;
        let own = &mut self.field.holder_hints.own;
        if let Some(index) = owned.filter(|&index| usize::from(index) < own.len()) {
            own[usize::from(index)] = held;
            return Some(index);
        }
        let index = u16::try_from(own.len())
            .ok()
            .filter(|&index| index < limit)?;
        own.push(held);
        Some(index)
    }

    /// The operands of own-constant hint `index` as a generated row reads it from the receiver's
    /// word (`IcOp::OwnConstant` over the word): the object's value bits and its value's bits;
    /// `None` where no hint is held at `index`. The object's word names its record alone, so equal
    /// words prove the hinted object, whatever site made the hint at that index: no atom compare.
    /// A swept prototype's record id is withheld, or its epoch advances, before another object may
    /// take the id, so a held hint never names another object.
    #[inline(always)]
    pub fn own_constant_word_operands(&self, index: u16) -> Option<(u64, u64)> {
        read_hint(&self.field.holder_hints.own, index, |hint| {
            Some((hint.holder.to_bits(), hint.value.to_bits()))
        })
    }

    /// Demand-map the probe column only once a register read needs it.
    fn own_probe(&mut self, site: u16) -> (&mut site_table::CacheSiteTable<u32>, usize) {
        let index = self.field_cache_index(site);
        let probes = &mut self.field.holder_hints.probes;
        if index >= probes.len() {
            probes.extend_empty(self.field.caches.len() - probes.len());
        }
        (probes, index)
    }

    /// The second hit consumes the probe. Only an object already watched as a
    /// prototype qualifies: marking an ordinary object would slow all its stores.
    #[cold]
    pub fn probe_own_constant(
        &mut self,
        site: u16,
        atom: Atom,
        id: u32,
        value: Value,
        limit: u16,
    ) -> OwnConstantProbe {
        use OwnConstantProbe::*;
        let (probes, index) = self.own_probe(site);
        let previous = probes.get(index);
        if previous == REFUSED {
            return Ordinary;
        }
        if previous == UNSEEN && id < REFUSED {
            probes.set(index, id);
            return ObserveAgain;
        }
        probes.set(index, REFUSED);
        if previous != id || id >= REFUSED {
            return Ordinary;
        }
        let record = self.heap.object_record_by_id(id);
        if !self.heap.object_was_used_as_prototype(Value::direct_object(id))
            || record.watched_subject(&self.heap.extras_arena).is_none()
        {
            return Ordinary;
        }
        self.hold_own_constant_hint(None, atom, Value::direct_object(id), value, limit)
            .map_or(Ordinary, Constant)
    }

    /// A missed constant goes back to the ordinary row, even if the site was reset.
    #[cold]
    pub fn refuse_own_constant(&mut self, site: u16) {
        let (probes, index) = self.own_probe(site);
        probes.set(index, REFUSED);
    }

    /// Whether own-constant hint `index` is held.
    #[cfg(any(test, feature = "test-support"))]
    #[quench_macros::test_visible]
    pub(super) fn own_constant_hint_live(&self, index: u16) -> bool {
        self.field
            .holder_hints
            .own
            .get(usize::from(index))
            .is_some_and(HeldCache::is_held)
    }
}
