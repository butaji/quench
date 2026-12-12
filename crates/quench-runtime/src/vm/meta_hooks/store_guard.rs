//! Typed-value field store guards (`KeyRule::TypedValue`): retained-nil tracking and admission.

use super::*;

impl Vm {
    #[inline]
    pub(in crate::vm) fn note_nil_retained_on_object(&mut self, receiver: Value, atom: Atom) {
        if self.atom.meta_hooks.nil_retained_proto_epoch.is_some()
            && self.is_nil_retained_atom(atom)
        {
            return;
        }
        if !self
            .object_data(receiver)
            .is_some_and(|d| d.has_meta_descriptor() && !d.proto().is_null())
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
        if self.atom.meta_hooks.newindex_installed
            || self.atom.meta_hooks.index_mutated
            || self.proto_mutated_after_nil()
        {
            return true;
        }
        let Some(data) = self.object_data(receiver) else {
            return true;
        };
        data.was_used_as_prototype()
            || (data.has_meta_descriptor()
                && (data.proto().is_null()
                    || (self.is_prototype_atom(atom)
                        && self.prototype_chain_defines_atom(receiver, atom))))
    }

    /// Admits an `undefined`/`nil` typed store and records retained nil when allowed.
    #[inline]
    pub fn typed_undefined_store_admitted(&mut self, receiver: Value, atom: Atom) -> bool {
        if self.typed_undefined_store_needs_general(receiver, atom) {
            return false;
        }
        self.note_nil_retained_on_object(receiver, atom);
        true
    }

    /// Reports whether a typed-value store to `atom` of `value` must use the general path.
    #[inline(always)]
    pub fn typed_store_needs_general(
        &mut self,
        receiver: Value,
        atom: Atom,
        value: Value,
        is_add_site: bool,
    ) -> bool {
        if self.is_meta_hook_write_atom(atom) || self.atom.meta_hooks.newindex_installed {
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
#[inline(always)]
pub(super) fn atom_bit(bits: &[u64], atom: Atom) -> bool {
    let idx = atom as usize;
    bits.get(idx / u64::BITS as usize)
        .is_some_and(|word| word & (1u64 << (idx % u64::BITS as usize)) != 0)
}

pub(super) fn set_atom_bit(bits: &mut Vec<u64>, atom: Atom) {
    let idx = atom as usize;
    let word = idx / u64::BITS as usize;
    if bits.len() <= word {
        bits.resize(word + 1, 0);
    }
    bits[word] |= 1u64 << (idx % u64::BITS as usize);
}
