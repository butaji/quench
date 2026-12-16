//! Accessor field cache: recording getters and setters for a site and answering them.

use quench_rows::SlotIndex;

use super::*;

use super::super::symbol_load_proof::{KIND_GETTER, KIND_GETTER_PAIR, KIND_GETTER_SLOT};
use quench_edge::{ShapeId, LayoutId};

/// The accessor fact kind of a slot's accessor, indexed by `SlotAccessor` (`Getter`, `Pair`,
/// `Attributes`).
const SLOT_ACCESSOR_KINDS: [u64; 3] = [KIND_GETTER_SLOT, KIND_GETTER_PAIR, KIND_GETTER];

impl Vm {
    /// Whether `receiver`'s own slot `slot` holds the accessor (`debug`'s `enabled` on each logger
    /// function): every receiver of the shape then holds its own getter there, read at each hit.
    fn own_accessor_holds(&self, receiver: &Object, slot: SlotIndex, stores: bool) -> bool {
        slot.index() < FIELD_CACHE_SLOT_CAPACITY
            && !receiver.has_side_descriptors(&self.heap.extras_arena)
            && self.slot_holds_accessor_part(receiver, slot, stores)
    }

    /// Records the accessor a field read (a store, with `stores`) at `site` meets on `object` or a prototype of it,
    /// when shapes answer every lookup from `object` to the holder. An own accessor's entry
    /// names no holder (`OWN_ACCESSOR`): a receiver of its shape holds its own accessor in
    /// that slot. Every prototype passed becomes a prototype first, and the entry keeps their
    /// chain's fact, so a later change to one retires the entry (`Vm::field_fact_dependent`).
    pub fn record_accessor_field_cache(
        &mut self,
        object: Value,
        atom: Atom,
        site: usize,
        stores: bool,
    ) {
        // The shared overflow site serves reads of every atom; an entry there would answer
        // one name's read with another's getter.
        if !self.field_cache_records(site) {
            return;
        }
        let Some(receiver) = self.shape_property_lookup(object, atom) else {
            return;
        };
        let (receiver_shape, prototype, receiver_layout) =
            (receiver.shape(), receiver.proto(), receiver.layout_id());
        let receiver_entry = (receiver_shape, receiver_layout, prototype);
        if let Some(slot) = self.shape_slot(receiver_shape, atom) {
            if self.own_accessor_holds(receiver, slot, stores) {
                self.record_own_accessor(site, object, atom, receiver_entry, slot);
            }
            return;
        }
        let Some(walk) = self.accessor_holder_walk(atom, prototype) else {
            return;
        };
        self.record_inherited_accessor(site, object, atom, receiver_entry, walk, stores);
    }

    /// The entry of an accessor `slot` of the prototype `holder`, `depth` links above the receiver
    /// `(shape, layout, prototype)`, that `record_accessor_field_cache` records for `site`, when the
    /// holder's slot holds an accessor a cache entry can name.
    fn record_inherited_accessor(
        &mut self,
        site: usize,
        object: Value,
        atom: Atom,
        receiver: (ShapeId, LayoutId, Value),
        holder: (Value, SlotIndex, u8),
        stores: bool,
    ) {
        let (receiver_shape, receiver_layout, prototype) = receiver;
        let (holder, slot, depth) = holder;
        let Some(holder_object) = self.heap.ordinary_object(holder) else {
            return;
        };
        if slot.index() >= FIELD_CACHE_SLOT_CAPACITY
            || !self.slot_holds_accessor_part(holder_object, slot, stores)
            || self.shape_is_dictionary(holder_object.shape())
        {
            return;
        }
        let holder_shape = holder_object.exact_shape();
        let slot_accessor = self.slot_accessor(holder_object.shape(), slot);
        // Marking a link that was no prototype yet changes no layout, so the walk's answer
        // holds under the subscription made after it.
        let Some(key) = self.inherited_accessor_key(holder_shape, prototype, depth) else {
            return;
        };
        self.record_accessor_fact(object, atom, receiver_layout, depth, slot, holder);
        let entry = Self::accessor_entry(
            (receiver_shape, receiver_layout, prototype),
            holder,
            slot,
            slot_accessor,
            Some(key),
        );
        self.record_accessor_entry(site, entry);
    }

    /// The field-fact key of an inherited accessor's holder, where the walk's answer has a subscriber.
    fn inherited_accessor_key(
        &mut self,
        holder_shape: ShapeId,
        prototype: Value,
        depth: u8,
    ) -> Option<FieldKey> {
        let key = FieldKey::holder(holder_shape, ProtoLink::of(prototype), depth);
        self.field_fact_dependent(key).is_some().then_some(key)
    }

    /// The accessor cache entry for the receiver `(shape, layout, prototype)` whose accessor at `slot`
    /// is named by `holder` (`OWN_ACCESSOR` for its own), with the slot's accessor and the entry's fact.
    /// Its getter is not read yet.
    fn accessor_entry(
        receiver: (ShapeId, LayoutId, Value),
        holder: Value,
        slot: SlotIndex,
        slot_accessor: super::super::SlotAccessor,
        fact: Option<FieldKey>,
    ) -> AccessorFieldCache {
        let (receiver_shape, layout, prototype) = receiver;
        AccessorFieldCache {
            receiver: receiver_shape.raw(),
            layout,
            prototype,
            holder,
            slot,
            slot_accessor,
            fact,
            next: NO_ACCESSOR_FIELD,
            getter: Value::UNDEFINED,
            answer: super::super::AccessorForward::None,
        }
    }

    /// The entry of an own accessor at `slot` of the receiver `(shape, layout, prototype)` that
    /// `record_accessor_field_cache` records for `site`, with its fact.
    fn record_own_accessor(
        &mut self,
        site: usize,
        object: Value,
        atom: Atom,
        receiver: (ShapeId, LayoutId, Value),
        slot: SlotIndex,
    ) {
        let (receiver_shape, receiver_layout, prototype) = receiver;
        let slot_accessor = self.slot_accessor(receiver_shape, slot);
        self.record_accessor_fact(object, atom, receiver_layout, 0, slot, Value::UNDEFINED);
        let entry = Self::accessor_entry(
            (receiver_shape, receiver_layout, prototype),
            OWN_ACCESSOR,
            slot,
            slot_accessor,
            None,
        );
        self.record_accessor_entry(site, entry);
    }

    /// The walk `record_accessor_field_cache` makes up the prototypes from `prototype` for `atom`:
    /// the first ordinary prototype whose shape holds the name, with its slot and how many links
    /// above the receiver it is. `None` where the walk meets an arguments object, a prototype
    /// without an ordinary shape that answers the name, or more links than a `u8` counts.
    fn accessor_holder_walk(&self, atom: Atom, prototype: Value) -> Option<(Value, SlotIndex, u8)> {
        let mut link = prototype;
        let mut depth = 0u8;
        loop {
            let data = self.heap.ordinary_object(link)?;
            if data.is_arguments_object(&self.heap.extras_arena) || self.shape_property_lookup(link, atom).is_none() {
                return None;
            }
            depth = depth.checked_add(1)?;
            if let Some(slot) = self.shape_slot(data.shape(), atom) {
                return Some((link, slot, depth));
            }
            link = data.proto();
        }
    }

    /// Records in the fact table the accessor an entry of `record_accessor_cache` proved:
    /// `hops` links above `object` (0: its own), at `slot` of `holder` (`object` itself for an
    /// own one). Only receivers proved reads start from and shapes outside dictionary mode,
    /// whose layout fixes where each name is.
    fn record_accessor_fact(
        &mut self,
        object: Value,
        atom: Atom,
        layout: LayoutId,
        hops: u8,
        slot: SlotIndex,
        holder: Value,
    ) {
        let key = PropertyKey::string(atom);
        let Some((receiver, holder_object, key32, slot32)) =
            self.accessor_fact_objects(object, key, hops, slot, holder)
        else {
            return;
        };
        let kind = SLOT_ACCESSOR_KINDS[self.slot_accessor(holder_object.shape(), slot) as usize];
        let holder_id = if hops == 0 {
            0
        } else {
            holder.direct_object_index().map_or(0, |id| id + 1)
        };
        let prototype = receiver.proto();
        let Some(subjects) = self.heap.chain_subjects(prototype, hops) else {
            return;
        };
        if let Some(entry) = self
            .proof
            .symbol_load
            .record_accessor(layout, key32, hops, slot32, kind, holder_id)
        {
            self.hold_fact(entry, &subjects);
        }
    }

    /// The receiver and holder objects a proved accessor fact of `key` reads, with the key and
    /// slot words its table entry stores; `None` where the read is not proved, or a shape is a
    /// dictionary, whose layout does not fix where the name is.
    fn accessor_fact_objects(
        &self,
        object: Value,
        key: PropertyKey,
        hops: u8,
        slot: SlotIndex,
        holder: Value,
    ) -> Option<(&Object, &Object, u32, u32)> {
        let receiver = self.proved_read_receiver(object, key)?;
        let holder_object = if hops == 0 {
            receiver
        } else {
            self.heap.object_record(holder)?
        };
        let (key32, slot32) = (key.key32()?, slot.word());
        if self.shape_is_dictionary(receiver.shape())
            || self.shape_is_dictionary(holder_object.shape())
        {
            return None;
        }
        Some((receiver, holder_object, key32, slot32))
    }

    /// The getter (`setter` false) or setter the fact table gives `key` on the record
    /// `receiver` (`record_accessor_fact`, `record_accessor` of a symbol-keyed proof): `Some`
    /// with the part, or `Some(None)` for an accessor without it, wherever the table holds an
    /// accessor answer; `None` otherwise. The one decoder of an accessor fact, for both named
    /// and symbol-keyed reads (`Vm::proved_getter`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn fact_accessor(
        &self,
        receiver: &Object,
        key: PropertyKey,
        setter: bool,
    ) -> Option<Option<Value>> {
        use super::super::symbol_load_proof::{KIND_GETTER, KIND_GETTER_PAIR};
        let key32 = key.key32()?;
        let layout = receiver.layout_id();
        let word = self.proof.symbol_load.word(layout, key32)?;
        let kind = word.kind();
        if !(KIND_GETTER..=KIND_GETTER_PAIR).contains(&kind) || receiver.has_side_descriptors(&self.heap.extras_arena) {
            return None;
        }
        let holder = if word.hops() == 0 {
            receiver
        } else {
            match self.proof.symbol_load.holder(layout, key32) {
                Some(id) if id != 0 => self.heap.object_record_by_id(id - 1),
                _ => self.proof_holder(receiver, word.hops())?,
            }
        };
        let slot = SlotIndex::from_usize(word.slot());
        self.fact_accessor_answer(kind, holder, slot, setter)
    }

    /// The accessor a symbol load fact of `kind` names at `slot` of `holder`: the setter or the getter,
    /// read from the holder's slot or its accessor pair. `None` where the fact does not answer.
    fn fact_accessor_answer(
        &self,
        kind: u64,
        holder: &Object,
        slot: SlotIndex,
        setter: bool,
    ) -> Option<Option<Value>> {
        use super::super::symbol_load_proof::{KIND_GETTER_PAIR, KIND_GETTER_SLOT};
        // SAFETY: the fact names `slot` of the holder's shape: the layout fixes an own holder's,
        // and the subjects that hold the entry an inherited one's.
        let stored = || unsafe { self.heap.property_get_shaped(holder, slot.index()) };
        Some(match kind {
            KIND_GETTER_SLOT => {
                if setter {
                    None
                } else {
                    Some(stored()?)
                }
            }
            KIND_GETTER_PAIR => match self.heap.get(stored()?) {
                Some(Cell::AccessorPair { setter: found, .. }) if setter => {
                    Some(*found).filter(|found| !found.is_undefined())
                }
                Some(Cell::AccessorPair { getter, .. }) => Some(*getter),
                _ => return None,
            },
            _ => {
                let attributes = self.slot_attributes(holder, slot)?;
                if setter {
                    attributes.setter
                } else {
                    attributes.getter
                }
            }
        })
    }

    /// Where `shape` keeps the getter of the accessor at `slot` (`SlotAccessor`).
    pub(in crate::vm) fn slot_accessor(
        &self,
        shape: ShapeId,
        slot: SlotIndex,
    ) -> super::super::SlotAccessor {
        match self.shape_slot_attributes(shape, slot) {
            _ if self.shape_is_dictionary(shape) => super::super::SlotAccessor::Attributes,
            Some(attributes) if attributes.slot_getter() => super::super::SlotAccessor::Getter,
            Some(attributes) if attributes.slot_accessor_pair() => super::super::SlotAccessor::Pair,
            _ => super::super::SlotAccessor::Attributes,
        }
    }

    /// Records `entry` among the site's accessor entries: one for its receiver shape is
    /// replaced, and a full site drops its oldest. An entry with a fact rests on it at its place.
    fn record_accessor_entry(&mut self, site: usize, entry: AccessorFieldCache) {
        let head = self.field.accessor_indices.get(site);
        let (fact, layout) = (entry.fact, entry.layout);
        let recorded = {
            let mut tables = self.field.tables.borrow_mut();
            record_mru_entry(&mut tables.accessors, head, ACCESSOR_FIELD_CACHE_WAYS, entry)
        };
        if let Some(slot) = recorded {
            self.field.accessor_indices.set(site, slot);
            self.note_field_cache_write(site);
        }
        if let Some(key) = fact
            && let Some(index) = self.accessor_index_of(site, layout)
        {
            self.rest_on(key, FieldRest::Accessor(index as usize));
        }
    }

    /// The newest accessor entry of `site` whose layout is `layout`: the place a just-recorded entry sits at, whichever
    /// way `record_mru_entry` recorded it.
    fn accessor_index_of(&self, site: usize, layout: LayoutId) -> Option<u32> {
        let tables = self.field.tables.borrow();
        mru_index_of(&tables.accessors, self.field.accessor_indices.get(site), u64::from(layout.raw()))
    }

    /// What native accessor `getter` returns for `this` where its call is a read of the
    /// receiver's internal slots that cannot throw for it, running no guest code and
    /// allocating nothing: a typed array's geometry and buffer, or a DataView's, Map's or
    /// Set's size accessors. `None`
    /// for any other getter or receiver, whose call the general path makes.
    #[inline]
    pub fn pure_native_getter_value(&self, getter: Value, this: Value) -> Option<Value> {
        self.pure_native_value(self.pure_native_getter(getter)?, this)
    }

    /// The native of `getter` where `pure_native_value` answers it: a function's native is
    /// fixed for its life, so a proof that names the getter may keep its native instead.
    pub(in crate::vm) fn pure_native_getter(&self, getter: Value) -> Option<Native> {
        match self.heap.function(getter)?.kind() {
            FunctionKind::Native(native) => Some(native),
            _ => None,
        }
    }

    /// `pure_native_getter_value` of the native getter `native`.
    pub(in crate::vm) fn pure_native_value(&self, native: Native, this: Value) -> Option<Value> {
        match native {
            Native::TypedArrayLengthGetter
            | Native::TypedArrayByteLengthGetter
            | Native::TypedArrayByteOffsetGetter
            | Native::TypedArrayBufferGetter => self.typed_array_getter_value(native, this),
            Native::DataViewByteLengthGetter | Native::DataViewByteOffsetGetter => {
                let (buffer, offset, length) = self.data_view_view(this)?;
                if self.array_buffer_out_of_bounds(buffer, offset, length) {
                    return None;
                }
                let value = if native == Native::DataViewByteLengthGetter {
                    length
                } else {
                    offset
                };
                Some(Value::number(value as f64))
            }
            Native::MapSizeGetter => self
                .heap
                .map_entries(this)
                .map(|entries| Value::number(entries.len() as f64)),
            Native::SetSizeGetter => self
                .heap
                .set_entries(this)
                .map(|entries| Value::number(entries.len() as f64)),
            _ => None,
        }
    }
}
