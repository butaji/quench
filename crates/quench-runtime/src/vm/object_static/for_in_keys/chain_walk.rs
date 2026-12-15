//! for-in's walk over an ordinary receiver's prototype chain: the key snapshot `shape_for_in_keys`
//! takes from the chain's shapes, and the shadowing rule that keeps each name once.

use super::*;
use crate::bitset::BitSet;
use crate::vm::cache_dependents::HeldCache;

impl Vm {
    /// The for-in key snapshot of an ordinary `receiver` (`Vm::object_for_in_keys`), from one walk
    /// of its chain: every enumerable string key along the chain, each once, in
    /// EnumerateObjectProperties order. The walk stops at the last object with an enumerable key,
    /// since later objects can neither add a key nor shadow one; a name an earlier object owns
    /// shadows the same name further on, enumerable or not. The last object's keys come from its
    /// memoized slots (`shape_enumerable_slots`), the others' from their own slots
    /// (`for_in_ordinary_names`). When every object of the chain has that memo and the last object
    /// is the receiver or none is enumerable, the keys are the receiver's own, and the walk records
    /// them as the memo a later loop reuses (`ForInOwnKeys`). The shapes the walk saw are recorded
    /// for the snapshot (`ForInWalk`). `None` sends a chain with an object whose keys do not live
    /// in its shape to the generic walk.
    pub(in crate::vm::object_static) fn shape_for_in_keys(
        &mut self,
        receiver: Value,
    ) -> Option<Value> {
        let ForInChain {
            chain,
            last,
            receiver_slots,
            slots_known,
        } = self.collect_for_in_chain(receiver)?;
        // The walk's objects up to the last enumerable key decide each key's enumerability.
        let walked = last.map_or(0, |last| last + 1);
        let provable = self.chain_provable(&chain[..walked]);
        if let Some(slots) =
            receiver_slots.filter(|_| slots_known && last.is_none_or(|last| last == 0))
        {
            return Some(self.record_receiver_for_in_keys(&chain, slots, provable));
        }
        let Some(last) = last else {
            return Some(self.array_of(&[]));
        };
        Some(self.walk_and_record_keys(&chain, last, provable))
    }

    /// The keys of the chain up to `last` (`walk_chain_keys`), recorded as the walk of their
    /// snapshot (`ForInWalk`) when every object of it is provable, else the walk is forgotten.
    fn walk_and_record_keys(
        &mut self,
        chain: &[(Value, u32)],
        last: usize,
        provable: bool,
    ) -> Value {
        let result = self.walk_chain_keys(chain, last);
        let keys = self.array_of(&result);
        if provable {
            self.shape
                .for_in
                .walked
                .record(keys, self.heap.collection_epoch(), &chain[..=last]);
        } else {
            self.shape.for_in.walked.forget();
        }
        keys
    }

    /// The chain of `receiver` that `shape_for_in_keys` walks, with the index of its last object that
    /// has an enumerable key (`None` if none has), the receiver's own memo and whether every object
    /// has one. `None` where an object's keys do not live in its shape.
    fn collect_for_in_chain(&mut self, receiver: Value) -> Option<ForInChain> {
        let mut chain = smallvec::SmallVec::<[(Value, u32); 4]>::new();
        let mut last = None;
        let mut receiver_slots = None;
        let mut slots_known = true;
        let mut current = receiver;
        while !current.is_null() {
            if !self.shape_lists_enumerable_keys(current) {
                return None;
            }
            if self.holds_index_keys(current) {
                return None;
            }
            let data = self.object_data(current)?;
            let (shape, prototype) = (data.shape(), data.proto());
            let slots = self.shape_enumerable_slots(current);
            let enumerable = self.has_enumerable_key(current, &slots);
            if chain.is_empty() {
                receiver_slots.clone_from(&slots);
            }
            slots_known &= slots.is_some();
            if enumerable {
                last = Some(chain.len());
            }
            chain.push((current, shape));
            current = prototype;
        }
        Some(ForInChain {
            chain,
            last,
            receiver_slots,
            slots_known,
        })
    }

    /// Whether `object` has an enumerable key: one of its memoized `slots`, else one of its own names.
    fn has_enumerable_key(&mut self, object: Value, slots: &Option<EnumerableSlots>) -> bool {
        match slots {
            Some(slots) => !slots.is_empty(),
            None => self
                .for_in_ordinary_names(object)
                .iter()
                .any(|&(_, enumerable)| enumerable),
        }
    }

    /// Whether every object of `chain` has no side descriptors and no dictionary shape, so that its
    /// keys are those its shape lists.
    fn chain_provable(&self, chain: &[(Value, u32)]) -> bool {
        chain.iter().all(|&(object, _)| {
            self.object_data(object).is_some_and(|data| {
                !data.has_side_descriptors(self.heap.extras_arena()) && !self.shape_is_dictionary(data.shape())
            })
        })
    }

    /// The keys of the chain up to its object `last`, each once and in order: an object's keys are
    /// its memoized slots where it has them, else its own names, and a name an earlier object owns
    /// is skipped.
    fn walk_chain_keys(&mut self, chain: &[(Value, u32)], last: usize) -> Vec<Value> {
        let mut visited = BitSet::default();
        let mut result: Vec<Value> = Vec::new();
        for (depth, &(object, _)) in chain[..=last].iter().enumerate() {
            let memo = if depth == last {
                self.shape_enumerable_slots(object)
            } else {
                None
            };
            match memo {
                Some(slots) => {
                    for &(atom, _) in slots.iter() {
                        if !Self::for_in_shadowed(&mut visited, atom, depth, last) {
                            result.push(self.atom_string(atom));
                        }
                    }
                }
                None => {
                    for (atom, enumerable) in self.for_in_ordinary_names(object) {
                        if Self::for_in_shadowed(&mut visited, atom, depth, last) || !enumerable {
                            continue;
                        }
                        result.push(self.atom_string(atom));
                    }
                }
            }
        }
        result
    }

    /// Whether `atom`, an own name of chain object `depth`, is shadowed by an earlier object of
    /// the chain. Objects before `last` record their names in `visited` for the objects after
    /// them, whatever the names' enumerability; the last object only checks.
    #[inline(always)]
    fn for_in_shadowed(visited: &mut BitSet, atom: Atom, depth: usize, last: usize) -> bool {
        if depth < last {
            !visited.insert_growing(atom as usize) && depth > 0
        } else {
            depth > 0 && visited.contains(atom as usize)
        }
    }

    /// The keys of `receiver`, which alone contributes to its walk (`shape_for_in_keys`): `slots`
    /// are its enumerable keys, `chain` the walk from it to the end of the chain. The keys are
    /// recorded as the memo `ForInOwnKeys` a later loop over such a receiver reuses, and the walk
    /// as the receiver's shape (`ForInWalk`), which is all a step over its keys needs.
    fn record_receiver_for_in_keys(
        &mut self,
        chain: &[(Value, u32)],
        slots: EnumerableSlots,
        provable: bool,
    ) -> Value {
        let (shape, epoch) = (chain[0].1, self.heap.collection_epoch());
        let names: Vec<Value> = slots
            .iter()
            .map(|&(atom, _)| self.atom_string(atom))
            .collect();
        let keys = self.array_of(&names);
        let slot_words = self.enumerated_slot_words(shape, &slots);
        // The memo holds while the chain past the receiver keeps its layouts (`hold_chain_to_end`).
        let prototype = chain.get(1).map_or(Value::NULL, |&(object, _)| object);
        let listed = ForInOwnKeys {
            shape,
            epoch,
            keys,
            slot_words,
            slots,
            prototype,
            valid: std::cell::RefCell::new(None),
            stepped: Default::default(),
        };
        self.shape.for_in.own_keys = HeldCache::hold(listed, |dependent| {
            self.hold_chain_to_end(prototype, dependent)
        });
        if provable {
            self.shape.for_in.walked.record(keys, epoch, &chain[..1]);
        } else {
            self.shape.for_in.walked.forget();
        }
        keys
    }

    /// The array of each of `slots`' slot in `shape` as an int, or `undefined` where a slot read
    /// does not answer its key: an index key, or a shape with accessors (`enumerated_key_get`).
    fn enumerated_slot_words(&mut self, shape: u32, slots: &EnumerableSlots) -> Value {
        let accessors = self.shape_may_have_accessors(shape);
        let words: Vec<Value> = slots
            .iter()
            .map(|&(atom, slot)| match u16::try_from(slot) {
                Ok(slot) if !accessors && self.plain_named_key(atom) => {
                    Value::integer(i32::from(slot))
                }
                _ => Value::UNDEFINED,
            })
            .collect();
        self.array_of(&words)
    }
}
