//! The accessor a site's recorded entry answers (`Vm::record_accessor_field_cache`).
use super::object::OWN_ACCESSOR;
use super::property_key::PropertyKey;
use super::Rests;
use quench_edge::LayoutId;
use super::*;

impl Vm {
    /// The getter a field read of `atom` at cache index `site` calls on `object`, when the
    /// site's recorded accessor still answers it.
    pub fn cached_field_getter(&self, object: Value, atom: Atom, site: usize) -> Option<Value> {
        if self.field.accessor_indices.get(site) == NO_ACCESSOR_FIELD {
            return None;
        }
        // The fact table first: one probe for the receiver's layout, whatever entries the
        // site rotates through.
        if let Some(receiver) = self.heap.object_record(object)
            && let Some(getter) = self.fact_accessor(receiver, PropertyKey::string(atom), false)
        {
            return getter;
        }
        self.cached_field_accessor(object, atom, site)?.0
    }

    /// The getter a read of `atom` calls on `object` once `getter_entry_read` missed at cache
    /// index `site`. For an object record that walk already took the site's entries, which
    /// name no getter, so only the fact table is probed: `cached_field_getter` would walk the
    /// same entries again. Any other receiver has no entry walk yet, so `cached_field_getter`
    /// makes it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn cached_getter_after_miss(
        &self,
        object: Value,
        atom: Atom,
        site: usize,
    ) -> Option<Value> {
        let Some(receiver) = self.heap.object_record(object) else {
            return self.cached_field_getter(object, atom, site);
        };
        if self.field.accessor_indices.get(site) == NO_ACCESSOR_FIELD {
            return None;
        }
        self.fact_accessor(receiver, PropertyKey::string(atom), false)
            .flatten()
    }

    /// The `Rests` of the prototype-held accessor entry `site` answers `object`'s `atom` with (`cached_accessor_on_prototype`),
    /// the fact that entry rests on. `None` where no such live entry rests on a fact.
    pub fn accessor_rests(&mut self, object: Value, atom: Atom, site: usize) -> Option<Rests> {
        let (_, cache) = self.receiver_entry(object, atom, site)?;
        let key = cache.fact?;
        self.rests_of(key)
    }

    /// Whether the accessor the site's recorded entry answers for `object` lives on its
    /// immediate prototype, whose values a hint's hold covers (`hold_getter_hint`).
    pub fn cached_accessor_on_prototype(&self, object: Value, atom: Atom, site: usize) -> bool {
        self.receiver_entry(object, atom, site)
            .is_some_and(|(receiver, cache)| {
                cache.holder != OWN_ACCESSOR && cache.holder == receiver.proto()
            })
    }

    /// The accessor functions the site's recorded entry answers for `object` (a store's
    /// setter, a read's getter): its getter, and its setter where it has one.
    pub fn cached_field_accessor(
        &self,
        object: Value,
        atom: Atom,
        site: usize,
    ) -> Option<ShapeAccessors> {
        // A site that never met an accessor has no entry to match, whatever the receiver.
        if self.field.accessor_indices.get(site) == NO_ACCESSOR_FIELD {
            return None;
        }
        let (receiver, cache) = self.receiver_entry(object, atom, site)?;
        self.entry_accessors(&cache, receiver)
    }

    /// The accessor functions `cache` names, which proves `receiver`'s shape and chain.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn entry_accessors(
        &self,
        cache: &AccessorFieldCache,
        receiver: &Object,
    ) -> Option<ShapeAccessors> {
        let holder = if cache.holder == OWN_ACCESSOR {
            (!receiver.has_side_descriptors(self.heap.extras_arena())).then_some(receiver)?
        } else {
            self.heap.ordinary_object(cache.holder)?
        };
        let held = self.heap.property_get(holder, cache.slot.index());
        match cache.slot_accessor {
            SlotAccessor::Getter => held.map(|getter| (Some(getter), None)),
            SlotAccessor::Pair => match self.heap.get(held?) {
                Some(Cell::AccessorPair { getter, setter }) => Some((Some(*getter), Some(*setter))),
                _ => None,
            },
            SlotAccessor::Attributes => self
                .slot_attributes(holder, cache.slot)
                .map(|attributes| (attributes.getter, attributes.setter)),
        }
    }

    /// `object`'s record and the site's entry for it. An entry is live while it holds its fact
    /// (`Vm::field_fact_dependent`), which empties it at the write that breaks it. An ordinary
    /// receiver matches its entry by layout, which holds its shape and prototype: a recorded
    /// layout is of a shaped receiver outside dictionary mode, so a match proves what
    /// `shape_property_lookup` would.
    fn receiver_entry(
        &self,
        object: Value,
        atom: Atom,
        site: usize,
    ) -> Option<(&Object, AccessorFieldCache)> {
        if let Some(receiver) = self.heap.object_record(object) {
            let layout = receiver.layout_id();
            return Some((receiver, self.site_entry(site, |cache| layout == cache.layout)?));
        }
        let receiver = self.shape_property_lookup(object, atom)?;
        let (shape, proto) = (receiver.shape(), receiver.proto());
        Some((
            receiver,
            self.site_entry(site, |cache| shape.raw() == cache.receiver && proto == cache.prototype)?,
        ))
    }

    /// The newest of the site's entries that `matches`.
    fn site_entry(
        &self,
        site: usize,
        matches: impl Fn(&AccessorFieldCache) -> bool,
    ) -> Option<AccessorFieldCache> {
        let tables = self.field.tables.borrow();
        let mut index = self.field.accessor_indices.get(site);
        while index != NO_ACCESSOR_FIELD {
            let cache = tables.accessors.get(index as usize)?;
            if matches(cache) {
                return Some(*cache);
            }
            index = cache.next;
        }
        None
    }

    /// One walk of the site's accessor entries at cache index `site` for `object`
    /// (getters-as-calls.md): the entry of its layout, which is live while its fact holds,
    /// names the getter its holder holds now. Where that is the getter the
    /// entry's forward was recognized from (`AccessorForward`), the forward is the call's
    /// value; else the getter is the one to call, found without the fact table's probe or a
    /// second walk (`cached_getter_after_miss`). `Miss` leaves the read to `cached_getter_after_miss`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn getter_entry_read(&self, object: Value, site: usize) -> GetterEntryRead {
        let index = self.field.accessor_indices.get(site);
        if index == NO_ACCESSOR_FIELD {
            return GetterEntryRead::Miss;
        }
        let Some(receiver) = self.heap.object_record(object) else {
            return GetterEntryRead::Miss;
        };
        let layout = receiver.layout_id();
        let Some(entry) = self.field.tables.borrow().accessors.get(index as usize).copied() else {
            return GetterEntryRead::Miss;
        };
        if entry.layout != layout {
            return self.getter_entry_chain(entry.next, object, receiver, layout);
        }
        self.accessor_entry_read(&entry, object, receiver)
    }

    /// The read at an accessor entry whose layout matched: the forward's value where the getter is the one
    /// the forward was recognized from, else the getter to call.
    fn accessor_entry_read(
        &self,
        entry: &AccessorFieldCache,
        object: Value,
        receiver: &Object,
    ) -> GetterEntryRead {
        let Some(getter) = self
            .entry_accessors(entry, receiver)
            .and_then(|(getter, _)| getter)
        else {
            return GetterEntryRead::Miss;
        };
        if entry.getter == getter
            && let Some(value) = self.forwarded_read(entry.answer, object)
        {
            return GetterEntryRead::Answer(value, getter);
        }
        GetterEntryRead::Call(getter)
    }

    /// The walk past the first entry, whose layout differs: the chain's later entries, the first that matches.
    #[cold]
    #[inline(never)]
    fn getter_entry_chain(
        &self,
        mut index: u32,
        object: Value,
        receiver: &Object,
        layout: LayoutId,
    ) -> GetterEntryRead {
        while index != NO_ACCESSOR_FIELD {
            let Some(entry) = self.field.tables.borrow().accessors.get(index as usize).copied()
            else {
                return GetterEntryRead::Miss;
            };
            if entry.layout == layout {
                return self.accessor_entry_read(&entry, object, receiver);
            }
            index = entry.next;
        }
        GetterEntryRead::Miss
    }

    /// The value a getter's forward (`AccessorForward`) gives for `object`, whose entry's
    /// layout matched: `None` where the forward's own field entry does not hold for it, or
    /// for no read forward.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn forwarded_read(&self, forward: AccessorForward, object: Value) -> Option<Value> {
        match forward {
            AccessorForward::Field(answer) => self.record_field_entry_hit(answer, object),
            AccessorForward::Constant(value) => Some(value),
            AccessorForward::Receiver => Some(object),
            AccessorForward::None => None,
        }
    }

    /// Records at the site's accessor entry that proves `object` (any of its ways, not only
    /// the newest: a getter on a prototype is read from receivers of many shapes, as Air's
    /// `Arg` kinds are) that its accessor `getter` does what `answer` says for a receiver of
    /// that layout (`getter_entry_read`).
    pub fn memoize_getter_answer(
        &mut self,
        object: Value,
        site: usize,
        getter: Value,
        answer: AccessorForward,
    ) {
        let Some(receiver) = self.heap.object_record(object) else {
            return;
        };
        if self.shape_is_dictionary(receiver.shape()) {
            return;
        }
        let layout = receiver.layout_id();
        let mut index = self.field.accessor_indices.get(site);
        let mut tables = self.field.tables.borrow_mut();
        while index != NO_ACCESSOR_FIELD {
            let Some(entry) = tables.accessors.get_mut(index as usize) else {
                return;
            };
            if entry.layout == layout {
                (entry.getter, entry.answer) = (getter, answer);
                return;
            }
            index = entry.next;
        }
    }
}

/// What one walk of a read site's accessor entries gives (`Vm::getter_entry_read`).
#[derive(Clone, Copy)]
pub enum GetterEntryRead {
    /// The forwarded value, and the getter whose call it stands for.
    Answer(Value, Value),
    /// The getter to call: the entry holds no forward for it, or its forward's field entry
    /// declined the receiver.
    Call(Value),
    /// No entry proves the receiver.
    Miss,
}
