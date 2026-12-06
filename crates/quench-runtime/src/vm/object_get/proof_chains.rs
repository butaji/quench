//! Vm object get: proof chains.

use super::*;

/// The answer of a data slot `slot` that the walk found `depth` prototypes up: an own slot for the
/// receiver, an inherited one otherwise.
fn data_slot_answer(depth: u8, slot: u32) -> super::super::symbol_load_proof::SymbolLoadAnswer {
    if depth == 0 {
        super::super::symbol_load_proof::SymbolLoadAnswer::Own(slot)
    } else {
        super::super::symbol_load_proof::SymbolLoadAnswer::Inherited { hops: depth, slot }
    }
}

/// The step past a link with no own answer: a null prototype ends the walk absent, any other
/// prototype is walked to.
fn proto_link_step(next: Value) -> LinkStep {
    if next.is_null() {
        LinkStep::Found(
            super::super::symbol_load_proof::SymbolLoadAnswer::Absent,
            Value::UNDEFINED,
        )
    } else {
        LinkStep::Next(next)
    }
}

/// One link of the proving walk (`prove_load_walk`): a verdict, an answer, or the prototype to
/// walk to next.
enum LinkStep {
    Stop(ProvedLoad),
    Found(super::super::symbol_load_proof::SymbolLoadAnswer, Value),
    Next(Value),
}

impl Vm {
    /// Whether every object from `object` up its prototype chain is ordinary and no arguments
    /// object, so an index key is a string key of its shape like any other.
    pub(super) fn ordinary_index_chain(&self, object: Value) -> bool {
        let mut current = object;
        loop {
            let Some(data) = self.heap.ordinary_object(current) else {
                return false;
            };
            if data.is_arguments_object() || self.string_wrapper_primitive(current).is_some() {
                return false;
            }
            current = data.proto();
            if current.is_null() {
                return true;
            }
        }
    }

    /// The object a proved read of `key` starts from: an ordinary object for any key, and for
    /// a symbol any object but a Proxy, since exotic objects differ only on string keys (a
    /// typed array's, iterator's or collection's `@@iterator`). An array's reads walk unproved
    /// (`plain_keyed_get`).
    #[inline(always)]
    pub(in crate::vm) fn proved_read_receiver(
        &self,
        object: Value,
        key: PropertyKey,
    ) -> Option<&Object> {
        if let Some(data) = self.heap.ordinary_object(object) {
            return Some(data);
        }
        // A name no exotic object answers off its shape: a collection, date, regexp, promise or
        // iterator holds every own name on its shape, and an array every one but its indices
        // and `length`, which `plain_named_key` leaves out.
        if let PropertyKey::String(atom) = key
            && self.plain_named_key(atom)
        {
            if let Some(data) = self.heap.ordinary_builtin_object(object) {
                return Some(data);
            }
            if self.heap.array(object).is_some() {
                return self.heap.object(object);
            }
        }
        if !matches!(key, PropertyKey::Symbol(_))
            || self.heap.array(object).is_some()
            || matches!(self.heap.get(object), Some(Cell::Proxy { .. }))
        {
            return None;
        }
        self.heap.object(object)
    }

    /// An object `plain_property_lookup` walks through as ordinary for `key`: what a proved
    /// read starts from (`proved_read_receiver`), or an array where `array_ordinary` says
    /// the key is none of its exotic ones.
    #[inline(always)]
    pub(super) fn plain_link(
        &self,
        object: Value,
        key: PropertyKey,
        array_ordinary: bool,
    ) -> Option<&Object> {
        self.proved_read_receiver(object, key).or_else(|| {
            (array_ordinary && self.heap.array(object).is_some())
                .then(|| self.heap.object(object))
                .flatten()
        })
    }

    /// `plain_property_get` of a symbol key or a key `plain_named_key` admits, answered by
    /// the proof of where the walk from a receiver of the same shape found it
    /// (`symbol_load_proofs`), or by `prove_symbol_load`.
    #[inline(always)]
    pub(super) fn plain_proved_get(&mut self, object: Value, key: PropertyKey) -> Option<Value> {
        let Some(data) = self.heap.ordinary_object(object) else {
            return self.plain_proved_get_past_own(object, key, None);
        };
        let probed = key.key32().map(|key32| {
            (
                data.layout_id(),
                self.symbol_load_proofs.word(data.layout_id(), key32),
            )
        });
        if let Some(word) = probed
            .and_then(|(_, word)| word)
            .filter(|word| word.kind() == super::super::symbol_load_proof::KIND_OWN)
        {
            // SAFETY: the proof recorded this slot for an own data property of this layout's shape.
            return Some(unsafe { self.heap.property_get_unchecked(data, word.slot()) });
        }
        self.plain_proved_get_past_own(object, key, probed)
    }

    /// `plain_proved_get` past an own-slot hit, given the entry its probe found for the
    /// receiver's layout (`probed`, the layout and the probe's answer, `None` once unprobed):
    /// the other answers, else the proving walk.
    #[inline(never)]
    pub(super) fn plain_proved_get_past_own(
        &mut self,
        object: Value,
        key: PropertyKey,
        probed: Option<(u32, Option<super::super::symbol_load_proof::FactWord>)>,
    ) -> Option<Value> {
        use super::super::symbol_load_proof::{
            KIND_ABSENT, KIND_GETTER, KIND_GETTER_PAIR, KIND_GETTER_SLOT, KIND_INHERITED, KIND_OWN,
        };
        let data = self.proved_read_receiver(object, key)?;
        if let Some(key32) = key.key32() {
            let word = match probed {
                Some((layout, word)) if layout == data.layout_id() => word,
                _ => self.symbol_load_proofs.word(data.layout_id(), key32),
            };
            if let Some(word) = word {
                // A proof's layout is an ordinary one, so the receiver is no namespace, deferred
                // module or arguments object; side descriptors could name the key outside its shape.
                let inherits = !data.has_side_descriptors();
                match word.kind() {
                    // SAFETY: the proof recorded this slot for an own data property of this shape.
                    KIND_OWN => {
                        return Some(unsafe {
                            self.heap.property_get_unchecked(data, word.slot())
                        });
                    }
                    KIND_INHERITED if inherits => {
                        let holder = match self.symbol_load_proofs.holder(data.layout_id(), key32) {
                            Some(id) if id != 0 => self.heap.object_record_by_id(id - 1),
                            _ => self.proof_holder(data, word.hops())?,
                        };
                        // SAFETY: the entry's subjects keep the holder and the shape its slot was recorded in.
                        return unsafe { self.heap.property_get_shaped(holder, word.slot()) };
                    }
                    KIND_ABSENT if inherits => return Some(Value::UNDEFINED),
                    KIND_GETTER | KIND_GETTER_SLOT | KIND_GETTER_PAIR
                        if inherits || word.hops() == 0 =>
                    {
                        return None;
                    }
                    _ => {}
                }
            }
        }
        self.prove_symbol_load(object, key)
    }

    /// `plain_symbol_get` past its proofs: the chain walk, recording where it found the key
    /// when every object it passed is a non-dictionary object whose shape alone says what it
    /// holds for the key (`proved_read_receiver`). Every prototype passed becomes a prototype first, whose subject holds
    /// the proof: a later change to one clears it.
    #[cold]
    #[inline(never)]
    pub(super) fn prove_symbol_load(&mut self, object: Value, key: PropertyKey) -> Option<Value> {
        match self.prove_load(object, key) {
            ProvedLoad::Value(value) => Some(value),
            ProvedLoad::Absent => Some(Value::UNDEFINED),
            ProvedLoad::Getter(_) => None,
            ProvedLoad::Unproved => self.plain_property_get(object, key),
        }
    }

    /// The walk of `prove_symbol_load`, recording what it proves: the value, an absent key, a
    /// getter (which only the general path calls), or a chain no proof covers.
    pub(in crate::vm) fn prove_load(&mut self, object: Value, key: PropertyKey) -> ProvedLoad {
        self.prove_load_walk(object, key)
            .unwrap_or(ProvedLoad::Unproved)
    }

    pub(super) fn prove_load_walk(
        &mut self,
        object: Value,
        key: PropertyKey,
    ) -> Option<ProvedLoad> {
        use super::super::symbol_load_proof::SymbolLoadAnswer;
        let data = self.proved_read_receiver(object, key)?;
        let (layout, prototype) = (data.layout_id(), data.proto());
        let mut current = object;
        let mut depth = 0u8;
        let (answer, value) = loop {
            match self.prove_link_step(layout, key, prototype, depth, current)? {
                LinkStep::Stop(verdict) => return Some(verdict),
                LinkStep::Found(answer, value) => break (answer, value),
                LinkStep::Next(next) => {
                    let Some(deeper) = depth.checked_add(1) else {
                        return Some(ProvedLoad::Unproved);
                    };
                    depth = deeper;
                    current = next;
                }
            }
        };
        // The walk's answer stands whether or not it is recorded; an unrecorded one is walked
        // again at its next miss.
        self.prove_symbol_chain(layout, key, prototype, depth, answer, current);
        Some(match answer {
            SymbolLoadAnswer::Absent => ProvedLoad::Absent,
            _ => ProvedLoad::Value(value),
        })
    }

    /// One link of `prove_load_walk`, the receiver or a prototype: its shape alone answers `key`
    /// (`Found`), the walk ends with a verdict (`Stop`), or the walk goes on to the prototype
    /// `next` (`Next`). `None` where a read the walk needs is missing.
    fn prove_link_step(
        &mut self,
        layout: u32,
        key: PropertyKey,
        prototype: Value,
        depth: u8,
        current: Value,
    ) -> Option<LinkStep> {
        // Every link, the receiver and each prototype alike, is one whose shape alone
        // answers the key: an ordinary object or builtin, or an array for a name that is
        // no index and not `length` (`Array.prototype` holding `constructor` or a
        // method). A prototype's subject retires the proof on any change to its layout,
        // whatever its kind (`Object::note_prototype_layout_change`).
        let Some(link) = self.proved_read_receiver(current, key) else {
            return Some(LinkStep::Stop(ProvedLoad::Unproved));
        };
        if self.link_is_opaque(link) {
            return Some(LinkStep::Stop(ProvedLoad::Unproved));
        }
        let link_shape = link.shape();
        if let Some(slot) = self.property_shape_slot(link_shape, key) {
            let accessors = self.shape_may_have_accessors(link_shape);
            let attributes = if accessors {
                Some(self.slot_attributes(link, slot)?)
            } else {
                None
            };
            if let Some(attributes) = attributes.filter(|attributes| attributes.accessor) {
                let verdict = self.prove_accessor_link(
                    layout,
                    key,
                    prototype,
                    depth,
                    current,
                    slot,
                    attributes.getter,
                );
                return Some(LinkStep::Stop(verdict));
            }
            return self.prove_data_link(link, slot, depth);
        }
        if link.has_side_descriptors() {
            return Some(LinkStep::Stop(ProvedLoad::Unproved));
        }
        Some(proto_link_step(link.proto()))
    }

    /// The step of `prove_link_step` on the data slot `slot` of the link `link`, found `depth`
    /// prototypes up. `None` where the slot's value or index cannot be read.
    fn prove_data_link(
        &self,
        link: &crate::heap::Object,
        slot: usize,
        depth: u8,
    ) -> Option<LinkStep> {
        let value = self.heap.property_get(link, slot)?;
        let slot = u32::try_from(slot).ok()?;
        Some(LinkStep::Found(data_slot_answer(depth, slot), value))
    }

    /// Whether the walk must stop at the link `link`: a namespace, a deferred module, an arguments
    /// object, or a dictionary shape, whose layout does not fix the answer for a key.
    fn link_is_opaque(&self, link: &crate::heap::Object) -> bool {
        link.is_module_namespace()
            || link.deferred_module().is_some()
            || link.is_arguments_object()
            || self.shape_is_dictionary(link.shape())
    }

    /// The verdict of `prove_link_step` on an accessor at `slot` of the link `current`, whose
    /// `getter` the walk returns. The accessor's getter is recorded for the chain when the
    /// `depth`-th prototype holds it and the chain's subjects hold the entry.
    fn prove_accessor_link(
        &mut self,
        layout: u32,
        key: PropertyKey,
        prototype: Value,
        depth: u8,
        current: Value,
        slot: usize,
        getter: Option<Value>,
    ) -> ProvedLoad {
        // An own accessor is a fact of the receiver's layout as an own data slot
        // is (a non-dictionary shape fixes each slot's kind); an inherited one
        // is held under the prototypes passed.
        if let Ok(slot) = u32::try_from(slot) {
            let answer =
                super::super::symbol_load_proof::SymbolLoadAnswer::Getter { hops: depth, slot };
            // Only an entry the chain's subjects hold is refined.
            if self.prove_symbol_chain(layout, key, prototype, depth, answer, current) {
                self.refine_getter_fact(layout, key, depth, slot, current);
            }
        }
        ProvedLoad::Getter(getter)
    }

    /// Records `answer` for `key` on receivers of `layout`, held under the subjects of the
    /// `depth` prototypes from `prototype` the walk passed (`Vm::prove_fact_chain`): whether
    /// it recorded the answer.
    pub(super) fn prove_symbol_chain(
        &mut self,
        layout: u32,
        key: PropertyKey,
        prototype: Value,
        depth: u8,
        answer: super::super::symbol_load_proof::SymbolLoadAnswer,
        holder: Value,
    ) -> bool {
        // A chain met for the first time is only noted: the receiver's own shape lacks the key
        // (`record_absent_own`, which no read answers by). Its second walk proves it. A
        // receiver whose layout is met once, as an object made per call and used as a
        // prototype at once (`Object.create(this)`), then marks no prototype and holds no
        // fact under their subjects for a proof no later read would use.
        if depth > 0
            && let Some(key32) = key.key32()
            && self.symbol_load_proofs.word(layout, key32).is_none()
        {
            self.symbol_load_proofs.record_absent_own(layout, key32);
            return false;
        }
        let Some(subjects) = self.heap.chain_subjects(prototype, depth) else {
            return false;
        };
        // A holder up the chain that is an object record: its id, plus one; any other holder
        // (an array's, a builtin's) is found by its hops (`Vm::proof_holder`).
        let holder = if depth > 0 {
            holder.direct_object_index().map_or(0, |id| id + 1)
        } else {
            0
        };
        match self
            .symbol_load_proofs
            .record_with_holder(layout, key, answer, holder)
        {
            Some(entry) => {
                self.hold_fact(entry, &subjects);
                true
            }
            None => false,
        }
    }

    /// The validity cell of the `depth` prototypes from `prototype` (`heap::ChainCell`), each
    /// marked a prototype first: it holds while none of them changes its layout (shape,
    /// prototype link, integrity, recorded descriptors) or dies, whatever other prototypes do.
    /// `None` where one has no subject, so no proof is recorded for that chain.
    pub(in crate::vm) fn chain_cell(
        &mut self,
        prototype: Value,
        depth: u8,
    ) -> Option<crate::heap::ChainCell> {
        let subjects = self.heap.chain_subjects(prototype, depth)?;
        Some(self.heap.dependencies().chain_cell(&subjects))
    }

    /// `chain_cell` for a proof made without marking: every one of the `depth` links from
    /// `prototype` must be a watched prototype already; `None` where one is not.
    pub(in crate::vm) fn watched_chain_cell(
        &self,
        prototype: Value,
        depth: u8,
    ) -> Option<crate::heap::ChainCell> {
        let mut subjects =
            smallvec::SmallVec::<[u32; crate::heap::INHERITED_FIELD_CACHE_MAX_DEPTH]>::new();
        let mut link = prototype;
        for _ in 0..depth {
            let object = self.heap.object(link)?;
            if !object.was_used_as_prototype() {
                return None;
            }
            subjects.push(object.watched_subject()?);
            link = object.proto();
        }
        Some(self.heap.dependencies().chain_cell(&subjects))
    }

    /// `chain_cell` of the whole chain from `prototype` to its end; `None` past `u8::MAX`
    /// links or where a link is no object.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn chain_cell_to_end(
        &mut self,
        prototype: Value,
    ) -> Option<crate::heap::ChainCell> {
        let depth = self.chain_depth(prototype)?;
        self.chain_cell(prototype, depth)
    }

    /// The links of the chain from `prototype` to its end; `None` past `u8::MAX` or where a
    /// link is no object.
    pub(super) fn chain_depth(&self, prototype: Value) -> Option<u8> {
        let mut depth = 0u8;
        let mut link = prototype;
        while !link.is_null() {
            link = self.heap.object(link)?.proto();
            depth = depth.checked_add(1)?;
        }
        Some(depth)
    }

    /// Makes the data dependency `dependency` retire when a link of the whole chain from
    /// `start` (itself included) changes its layout or dies, each marked a prototype first
    /// (`Dependencies::hold_layouts`); `false` where a link has no subject or a table is full.
    pub fn hold_chain_layouts(
        &mut self,
        start: Value,
        dependency: &std::rc::Rc<dyn crate::code_dependencies::DependentCode>,
    ) -> bool {
        let Some(subjects) = self
            .chain_depth(start)
            .and_then(|depth| self.heap.chain_subjects(start, depth))
        else {
            return false;
        };
        self.heap.dependencies().hold_layouts(&subjects, dependency)
    }

    /// Holds fact-table entry `entry` under `subjects`, whose change clears it.
    pub(in crate::vm) fn hold_fact(&self, entry: u32, subjects: &[u32]) {
        if let Some(store) = self.symbol_load_proofs.store_handle() {
            self.heap.dependencies().prove_fact(store, entry, subjects);
        }
    }

    /// Rewrites the getter fact `prove_symbol_chain` just recorded with where its holder's
    /// shape keeps the getter (`SlotAccessor`), so a hit reads it without the slot attributes.
    /// The rewrite takes the same entry, which the chain's subjects already hold.
    pub(super) fn refine_getter_fact(
        &self,
        layout: u32,
        key: PropertyKey,
        depth: u8,
        slot: u32,
        holder: Value,
    ) {
        use super::super::symbol_load_proof::{KIND_GETTER, KIND_GETTER_PAIR, KIND_GETTER_SLOT};
        let (Some(key32), Some(data)) = (key.key32(), self.heap.object(holder)) else {
            return;
        };
        let kind = match self.slot_accessor(data.shape(), slot as usize) {
            super::super::SlotAccessor::Getter => KIND_GETTER_SLOT,
            super::super::SlotAccessor::Pair => KIND_GETTER_PAIR,
            super::super::SlotAccessor::Attributes => KIND_GETTER,
        };
        if kind != KIND_GETTER {
            // An own accessor's holder is each receiver itself, never the one recorded.
            let holder_id = if depth == 0 {
                0
            } else {
                holder.direct_object_index().map_or(0, |id| id + 1)
            };
            self.symbol_load_proofs
                .record_accessor(layout, key32, depth, slot, kind, holder_id);
        }
    }
}
