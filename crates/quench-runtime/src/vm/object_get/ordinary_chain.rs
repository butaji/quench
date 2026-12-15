//! The `[[Get]]` walk of a non-index string key along ordinary records, one shape lookup per
//! link: the part of `get_property_with_receiver` that needs no exotic handling.

use quench_rows::SlotIndex;

use super::super::{Atom, JsError, PropertyKey, ResidualProgram, Value, Vm};
use std::ops::ControlFlow;

/// Where `Vm::ordinary_chain_read` stopped.
pub enum ChainRead {
    /// The key's data value.
    Value(Value),
    /// No link holds the key.
    Absent,
    /// The key is an accessor, with its getter if it has one.
    Getter(Option<Value>),
    /// A link the walk leaves to the general read (exotic, or holding the key off its shape).
    Exotic(Value),
}

impl Vm {
    /// One step of `get_property_with_receiver`'s walk from `object`: the read's completion
    /// where the ordinary chain decides it (a getter is called with `receiver`), else the
    /// link the general read continues from. Private names are not chain keys.
    pub(in crate::vm) fn ordinary_chain_step(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        receiver: Value,
        private_name: bool,
    ) -> ControlFlow<Result<Value, JsError>, Value> {
        let read = if private_name {
            None
        } else {
            self.ordinary_chain_read_proved(object, atom)
        };
        match read {
            Some(ChainRead::Value(value)) => ControlFlow::Break(Ok(value)),
            Some(ChainRead::Absent) => ControlFlow::Break(Ok(Value::UNDEFINED)),
            Some(ChainRead::Getter(getter)) => {
                ControlFlow::Break(getter.map_or(Ok(Value::UNDEFINED), |getter| {
                    self.call_value(p, getter, receiver, &[])
                }))
            }
            Some(ChainRead::Exotic(link)) => ControlFlow::Continue(link),
            None => ControlFlow::Continue(object),
        }
    }

    /// The read of `atom` from `object` along the records whose shapes alone say what they
    /// hold. `None` where the key is an index, which exotic receivers answer by position.
    pub(in crate::vm) fn ordinary_chain_read(
        &self,
        mut object: Value,
        atom: Atom,
    ) -> Option<ChainRead> {
        if self.is_array_index_atom(atom) {
            return None;
        }
        let key = PropertyKey::string(atom);
        loop {
            let Some(data) = self.heap.object_record(object) else {
                return Some(ChainRead::Exotic(object));
            };
            if data.has_exotic_access() {
                return Some(ChainRead::Exotic(object));
            }
            match self.property_shape_slot(data.shape(), key) {
                Some(slot)
                    if !(self.proto_mutated_after_nil()
                        && self.has_metatable(data)
                        && self.retained_nil_slot(data, slot)) =>
                {
                    return Some(self.chain_slot_read(object, data, slot));
                }
                _ if data.has_side_descriptors(&self.heap.extras_arena) || self.needs_meta_index_fallback(data) => {
                    return Some(ChainRead::Exotic(object));
                }
                _ => {}
            }
            object = data.proto();
            if object.is_null() {
                return Some(ChainRead::Absent);
            }
        }
    }

    /// `ordinary_chain_read` through the (shape, key) proofs (`symbol_load_proofs`), which
    /// answer an ordinary receiver's own, inherited or absent key in one probe; a miss walks
    /// once, recording what the walk proves (`Vm::prove_load`). Keys no proof covers, and
    /// receivers no proof starts from, take the plain walk.
    pub fn ordinary_chain_read_proved(&mut self, object: Value, atom: Atom) -> Option<ChainRead> {
        if !self.plain_named_key(atom) {
            return self.ordinary_chain_read(object, atom);
        }
        let key = PropertyKey::string(atom);
        let Some(data) = self.proved_read_receiver(object, key) else {
            return self.ordinary_chain_read(object, atom);
        };
        if self.proto_mutated_after_nil() && self.has_metatable(data) {
            return self.ordinary_chain_read(object, atom);
        }
        // A proof's shape is an ordinary one; side descriptors could name the key off it.
        let inherits = !data.has_side_descriptors(&self.heap.extras_arena) && !self.needs_meta_index_fallback(data);
        if let Some(read) = self.proved_answer(data, key, inherits)? {
            return Some(read);
        }
        match self.prove_load(object, key) {
            super::ProvedLoad::Value(value) => Some(ChainRead::Value(value)),
            super::ProvedLoad::Absent => Some(ChainRead::Absent),
            // The walk read the accessor's attributes where it found it: no second walk.
            super::ProvedLoad::Getter(getter) => Some(ChainRead::Getter(getter)),
            super::ProvedLoad::Unproved => self.ordinary_chain_read(object, atom),
        }
    }

    /// The holder of `key` that the proofs of the receiver `data` name `hops` prototypes up: the
    /// record a proof recorded for the key, or else the `hops`th prototype of `data`.
    fn proved_holder<'a>(
        &'a self,
        data: &'a crate::heap::Object,
        key: PropertyKey,
        hops: u8,
    ) -> Option<&'a crate::heap::Object> {
        match key
            .key32()
            .and_then(|key32| self.proof.symbol_load.holder(data.layout_id(), key32))
        {
            Some(id) if id != 0 => Some(self.heap.object_record_by_id(id - 1)),
            _ => self.proof_holder(data, hops),
        }
    }

    /// The read the shape proofs of `key` answer on the ordinary receiver `data`. `Some(None)` where
    /// they leave the read to the walk, and `None` where a proved holder is missing, which ends the
    /// proved read there.
    fn proved_answer(
        &self,
        data: &crate::heap::Object,
        key: PropertyKey,
        inherits: bool,
    ) -> Option<Option<ChainRead>> {
        use super::super::symbol_load_proof::SymbolLoadAnswer;
        let answer = match self.proof.symbol_load.answer(data.layout_id(), key) {
            // SAFETY: the proof recorded this slot for an own data property of this shape.
            Some(SymbolLoadAnswer::Own(slot)) => Some(ChainRead::Value(unsafe {
                self.heap.property_get_unchecked(data, slot as usize)
            })),
            Some(SymbolLoadAnswer::Inherited { hops, slot }) if inherits => {
                let holder = self.proved_holder(data, key, hops)?;
                // SAFETY: the chain epoch keeps the holder and the shape its slot was recorded in.
                unsafe { self.heap.property_get_shaped(holder, slot as usize) }
                    .map(ChainRead::Value)
            }
            Some(SymbolLoadAnswer::Absent) if inherits => Some(ChainRead::Absent),
            // An accessor (a class getter, as reactive state's computed reads are, or an own
            // one, which side descriptors cannot shadow): its getter from the holder's slot,
            // without the walk.
            Some(SymbolLoadAnswer::Getter { hops, slot }) if inherits || hops == 0 => {
                let holder = self.proved_holder(data, key, hops)?;
                self.slot_attributes(holder, SlotIndex::from_word(slot))
                    .filter(|attributes| attributes.accessor)
                    .map(|attributes| ChainRead::Getter(attributes.getter))
            }
            _ => None,
        };
        Some(answer)
    }

    /// What the shape-held property at `slot` of `data`, the record of `object`, reads as.
    fn chain_slot_read(&self, object: Value, data: &crate::heap::Object, slot: SlotIndex) -> ChainRead {
        if self.shape_may_have_accessors(data.shape())
            && let Some(attributes) = self.slot_attributes(data, slot)
            && attributes.accessor
        {
            return ChainRead::Getter(attributes.getter);
        }
        self.slot_data_value(data, slot)
            .map_or(ChainRead::Exotic(object), ChainRead::Value)
    }

    /// The atom a `Reflect` read of the string `key` names, unless it is a private name, which
    /// no chain read answers.
    fn reflect_named_atom(&self, key: Value) -> Option<Atom> {
        let atom = self.lookup_string_atom(key)?;
        // An index key is no shape's: the indexed store answers it.
        (!self.is_private_name(atom) && !self.is_array_index_atom(atom))
            .then_some(atom)
    }

    /// The dense element an index `key` names on the array `target`, where the array is not one-based:
    /// `None` where the key is no index (the named read answers it), `Some(None)` for a key that is no string.
    fn array_index_read(&self, target: Value, key: Value) -> Option<Option<ChainRead>> {
        let array = self.heap.array(target)?;
        if array.is_one_based(&self.heap.extras_arena, &self.heap.element_arena) {
            return None;
        }
        let Some(name) = self.heap.string(key) else {
            return Some(None);
        };
        let index = super::super::object_static::array_index(name.host_string())?;
        // A present dense element is an own data property; any other index is the general read's.
        let element = array
            .element_at(index as usize, &self.heap.extras_arena, &self.heap.element_arena)
            .filter(|element| !element.is_deleted());
        Some(element.map(ChainRead::Value))
    }

    /// The chain read a `Reflect.get` or `Reflect.has` of the string `key` on `target` makes
    /// where shapes alone decide it: an ordinary record's chain, or an array's `length` and
    /// its non-index names. `None` for any other target or key, and wherever the walk meets an
    /// exotic link.
    pub fn reflect_chain_read(&mut self, target: Value, key: Value) -> Option<ChainRead> {
        // An ordinary record first, the common target (a proxy's): no array probe.
        if self.heap.object_record(target).is_some() {
            let atom = self.reflect_named_atom(key)?;
            return self
                .ordinary_chain_read_proved(target, atom)
                .filter(|read| !matches!(read, ChainRead::Exotic(_)));
        }
        if let Some(read) = self.array_index_read(target, key) {
            return read;
        }
        let atom = self.reflect_named_atom(key)?;
        self.heap.array(target)?;
        if atom == self.atom.length {
            return self
                .own_array_length(target)
                .map(|length| ChainRead::Value(Value::length(length)));
        }
        match self.plain_property_lookup(target, PropertyKey::string(atom))? {
            Some(value) => Some(ChainRead::Value(value)),
            None => Some(ChainRead::Absent),
        }
    }
}
