//! Retained-`nil` slot tracking and prototype-atom invalidation for metatable-backed objects.

use super::super::property_key::PropertyKey;
use super::super::*;
use super::MAX_META_CHAIN;

impl Vm {
    /// Reports whether any prototype shape changed after a typed `nil` assignment was retained.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proto_mutated_after_nil(&self) -> bool {
        self.atom.meta_hooks.proto_mutated_after_nil
            || matches!(
                self.atom.meta_hooks.nil_retained_proto_epoch,
                Some(epoch) if self.heap.prototype_shape_mutations() != epoch
            )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn is_prototype_atom(&self, atom: Atom) -> bool {
        atom_bit(&self.atom.meta_hooks.prototype_atoms, atom)
    }

    pub(in crate::vm) fn mark_prototype_atom(&mut self, atom: Atom) {
        set_atom_bit(&mut self.atom.meta_hooks.prototype_atoms, atom);
    }

    pub(in crate::vm) fn mark_prototype_shape_atoms(&mut self, proto: Value) {
        let mut current = proto;
        for _ in 0..MAX_META_CHAIN {
            let Some(data) = self.object_data(current) else {
                break;
            };
            let (shape, next) = (data.shape(), data.proto());
            let len = self.shape_lookup_index(shape).entries.len();
            for idx in 0..len {
                let (prop_key, slot) = self.shape_lookup_index(shape).entries[idx];
                if let PropertyKey::String(atom) = prop_key
                    && slot != super::super::shape_lookup::VACANT_SLOT
                {
                    self.mark_prototype_atom(atom);
                }
            }
            if next.is_null() {
                break;
            }
            current = next;
        }
    }

    /// The prototype-shape count before an add of `key`, which `sync_prototype_nil_invalidation`
    /// takes after it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn prototype_mutations_before_add(&self) -> u64 {
        self.heap.prototype_shape_mutations()
    }

    /// Synchronizes lazy prototype-shape mutation invalidation after the adds of `keys`, one
    /// change of the prototype-shape count (a run of adds publishes once), which found the
    /// count at `before`. Where that change is the only prototype change since the baseline,
    /// the hazard is those atoms: a prototype gaining atoms no retained `nil` names moves the
    /// baseline; any other change latches. Every atom a prototype gains is named a prototype's,
    /// for the store gate.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn sync_prototype_nil_invalidation(&mut self, keys: &[PropertyKey], before: u64) {
        let now = self.heap.prototype_shape_mutations();
        if now != before {
            for key in keys {
                if let PropertyKey::String(atom) = *key {
                    self.mark_prototype_atom(atom);
                }
            }
        }
        let Some(epoch) = self.atom.meta_hooks.nil_retained_proto_epoch else {
            return;
        };
        if self.atom.meta_hooks.proto_mutated_after_nil || now == epoch {
            return;
        }
        self.settle_prototype_add(keys, before == epoch && now == before.wrapping_add(1));
    }

    #[cold]
    #[inline(never)]
    fn settle_prototype_add(&mut self, keys: &[PropertyKey], only_these_adds: bool) {
        let shadowed = keys.iter().any(|key| match *key {
            PropertyKey::String(atom) => atom_bit(&self.atom.meta_hooks.nil_retained_atoms, atom),
            _ => false,
        });
        if !only_these_adds || shadowed {
            self.note_prototype_mutation_after_nil();
            return;
        }
        self.atom.meta_hooks.nil_retained_proto_epoch = Some(self.heap.prototype_shape_mutations());
    }

    #[inline]
    pub(in crate::vm) fn note_nil_retained_on_object(&mut self, receiver: Value, atom: Atom) {
        if !self
            .object_data(receiver)
            .is_some_and(|data| self.has_metatable(data) && !data.proto().is_null())
        {
            return;
        }
        set_atom_bit(&mut self.atom.meta_hooks.nil_retained_atoms, atom);
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_none() {
            self.atom.meta_hooks.nil_retained_proto_epoch =
                Some(self.heap.prototype_shape_mutations());
        }
    }

    #[inline]
    pub(in crate::vm) fn typed_undefined_store_needs_general(
        &self,
        receiver: Value,
        atom: Atom,
    ) -> bool {
        if self.meta_newindex_installed()
            || self.atom.meta_hooks.index_mutated
            || self.proto_mutated_after_nil()
        {
            return true;
        }
        let Some(data) = self.object_data(receiver) else {
            return true;
        };
        self.heap.object_was_used_as_prototype(receiver)
            || (self.has_metatable(data)
                && (data.proto().is_null()
                    || (self.is_prototype_atom(atom)
                        && self.prototype_chain_defines_atom(receiver, atom))))
    }

    /// Reports whether a typed-value store to `atom` of `value` must use the general path.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn typed_store_needs_general(
        &mut self,
        receiver: Value,
        atom: Atom,
        value: Value,
        is_add_site: bool,
    ) -> bool {
        if self.is_meta_hook_write_atom(atom) || self.meta_newindex_installed() {
            return true;
        }
        if !value.is_undefined() {
            return false;
        }
        if is_add_site || self.typed_undefined_store_needs_general(receiver, atom) {
            return true;
        }
        self.note_nil_retained_on_object(receiver, atom);
        false
    }
}

/// Whether `atom`'s bit is set in an atom-indexed bitset.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn atom_bit(bits: &[u64], atom: Atom) -> bool {
    let idx = atom.index();
    bits.get(idx / u64::BITS as usize)
        .is_some_and(|word| word & (1u64 << (idx % u64::BITS as usize)) != 0)
}

fn set_atom_bit(bits: &mut Vec<u64>, atom: Atom) {
    let idx = atom.index();
    let word = idx / u64::BITS as usize;
    if bits.len() <= word {
        bits.resize(word + 1, 0);
    }
    bits[word] |= 1u64 << (idx % u64::BITS as usize);
}
