//! Field store paths: polymorphic, uncached and cached [[Set]] of a named field.

use quench_rows::SlotIndex;

use super::*;
use quench_edge::{ShapeId, LayoutId};
use crate::staged::Strictness;

impl Vm {
    /// `set_field_cached` past the inline own-data store hits, so only the add half of the cache
    /// can still hit.
    #[inline(never)]
    pub(super) fn set_field_polymorphic<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        // Only an ordinary object reaches the shape cache: a nullish base falls through to the uncached path's TypeError.
        if self.set_field_cache_hit(p, object, atom, value, site) {
            return Ok(());
        }
        if self.is_typed_array_element(object, atom) {
            return self.set_property_with_program_mode::<S>(p, object, atom, value);
        }
        self.set_field_uncached::<S>(p, object, atom, value, site)
    }

    /// The shape-cache miss path of `set_field_cached`: nullish and primitive bases, proxies,
    /// private names and generic property assignment.
    #[inline(never)]
    pub(super) fn set_field_uncached<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        if self.set_field_base_checks(p, object, atom, value)? {
            return Ok(());
        }
        if let Some((target, handler)) = self.proxy_parts(object) {
            return self.set_field_through_proxy::<S>(p, object, target, handler, atom, value);
        }
        if let Some(res) = self.set_field_intercepted_target::<S>(p, object, atom, value) {
            return res;
        }
        let own = self.own_property(object, atom).is_some();
        if self.set_accessor_or_refusal::<S>(p, object, atom, value, site, own)? {
            return Ok(());
        }
        if self.is_array_length_store(object, atom) {
            return self.set_array_length_field::<S>(p, object, value);
        }
        self.set_field_store(p, object, atom, value, site)
    }

    fn set_field_intercepted_target<S: Strictness>(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Option<Result<(), JsError>> {
        if !self.is_object_like(object) {
            return Some(if p.key_rule == crate::bytecode::KeyRule::TypedValue {
                self.set_property_with_program_mode::<S>(p, object, atom, value)
            } else {
                self.set_field_on_primitive::<S>(p, object, atom, value)
            });
        }
        let own_val = self.own_property(object, atom);
        let own = own_val.is_some();
        let own_live = own_val.is_some_and(|v| !v.is_undefined());
        let typed_meta = p.key_rule == crate::bytecode::KeyRule::TypedValue
            && ((value.is_undefined() && !self.plain_nil_retention(p, object, atom, value))
                || (!own_live && self.raw_meta_hook(object, super::MetaHook::NewIndex).is_some()));
        // Private initialization owns the receiver's hidden storage. A Proxy
        // in its public prototype chain cannot observe or mediate that write.
        let chain_proxy = !own && !self.is_private_name(atom) && self.prototype_chain_contains_proxy(object);
        (typed_meta || chain_proxy)
            .then(|| self.set_property_with_program_mode::<S>(p, object, atom, value))
    }

    /// The store `set_field_uncached` makes once the accessor and refusal checks pass: a private name
    /// is stored directly, an unspecialized program writes generically, and a specialized one writes
    /// through the field caches.
    fn set_field_store(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        if self.is_private_name(atom) {
            self.set_property(object, atom, value)?;
            return Ok(());
        }
        if !self.specialized
            || !p.specialized
            || self.is_meta_hook_write_atom(atom)
            || (p.key_rule == crate::bytecode::KeyRule::TypedValue
                && value.is_undefined()
                && !self.plain_nil_retention(p, object, atom, value))
        {
            return self.set_property_with_program(p, object, atom, value);
        }
        if p.key_rule == crate::bytecode::KeyRule::TypedValue && value.is_undefined() {
            self.note_nil_retained_on_object(object, atom);
        }
        self.set_field_store_cached(object, atom, value, site)
    }

    /// Whether a typed `nil` store to `atom` of `object` is the plain write of `undefined` over an
    /// own slot the typed store keeps, as `handle_typed_named_write` keeps it: no hook runs (no
    /// metatable, or a live own value `__newindex` never sees), the slot hides no prototype's, and
    /// the receiver is no metatable itself. The field caches then take it as any other value, and
    /// the store notes the retained nil (`note_nil_retained_on_object`).
    fn plain_nil_retention(
        &self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> bool {
        let Some(data) = self.object_data(object) else {
            return false;
        };
        let metatabled = self.has_metatable(data);
        p.key_rule == crate::bytecode::KeyRule::TypedValue
            && value.is_undefined()
            && !self.is_metatable(data)
            && (metatabled || data.proto().is_null())
            && self
                .own_property(object, atom)
                .is_some_and(|own| !metatabled || !own.is_undefined())
            && !self.typed_undefined_store_needs_general(object, atom)
            && !(metatabled && self.prototype_chain_defines_atom(object, atom))
    }

    /// The checks `set_field_uncached` makes first: a wasm GC object and a nullish base refuse the
    /// write, and a private name's own store settles it. `true` where the write is settled.
    fn set_field_base_checks(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Result<bool, JsError> {
        if self.is_wasm_gc_object(object) {
            return Err(self.wasm_gc_opaque_error(p));
        }
        // Assignment to a nullish base is an abrupt completion regardless of
        // strictness. Keep it on the canonical realm-owned TypeError path;
        // the generic object mutator's fallback error is not an ECMAScript
        // error object and loses constructor identity at the Test262 boundary.
        if object.is_null() || object.is_undefined() {
            let key = self.atom_name(atom).to_owned();
            return Err(self.nullish_assignment_error(p, object, &key));
        }
        Ok(self.is_private_name(atom) && self.set_private_field_value(p, object, atom, value))
    }

    /// The specialized store of `set_field_uncached`: a write through the field caches' entries
    /// where they hold, and otherwise a generic write that fills them for the next one.
    fn set_field_store_cached(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> Result<(), JsError> {
        let site = self.field_cache_index(site);
        let existing = self
            .object_data(object)
            .and_then(|data| self.shape_slot(data.shape(), atom));
        self.check_property_write(object, atom, existing.is_some())?;
        let cached = self
            .object_data(object)
            .map(|data| (data.shape(), data.layout_id()));
        let add_prototype_guard =
            if existing.is_none() && cached.is_some() && self.field_add_atom_eligible(atom) {
                self.add_prototype_guard(object, PropertyKey::string(atom))
            } else {
                None
            };
        if let Some((shape, _)) = cached
            && self.try_cached_field_store(object, shape, value, site)
        {
            return Ok(());
        }
        let Some(slot) = self.store_property_slot(object, PropertyKey::string(atom), value)? else {
            return Ok(());
        };
        self.fill_field_store_cache(
            site,
            object,
            atom,
            (slot, existing.is_none()),
            cached,
            add_prototype_guard,
        );
        Ok(())
    }

    /// Fills the field caches after `set_field_store_cached`'s generic write: the entry of the
    /// slot the property now holds, and when the write added the property, the add entry that
    /// reproduces it from the shape it was added to.
    fn fill_field_store_cache(
        &mut self,
        site: usize,
        object: Value,
        atom: Atom,
        (slot, added): (SlotIndex, bool),
        cached: Option<(ShapeId, LayoutId)>,
        add_prototype_guard: Option<AddPrototypeGuard>,
    ) {
        let (Some((shape, layout)), Some(data)) = (cached, self.object_data(object)) else {
            return;
        };
        let data_shape = data.shape();
        if (self.proto_mutated_after_nil() || self.meta_newindex_installed())
            && self.has_metatable(data)
        {
            return;
        }
        let admits_add = self.object_admits_cached_add(data);
        if slot.index() <= u16::MAX as usize && !self.shape_is_dictionary(data_shape) {
            self.record_field_write_caches(
                site,
                atom,
                (admits_add, added, shape, layout),
                (data_shape, slot),
                add_prototype_guard,
            );
        }
    }

    fn record_field_write_caches(
        &mut self,
        site: usize,
        atom: Atom,
        (admits_add, added, shape, layout): (bool, bool, ShapeId, LayoutId),
        (data_shape, slot): (ShapeId, SlotIndex),
        add_prototype_guard: Option<AddPrototypeGuard>,
    ) {
        if admits_add {
            self.record_store_add(
                site,
                atom,
                (added, shape, layout),
                (data_shape, slot),
                add_prototype_guard,
            );
        }
        self.record_field_cache(
            site,
            FieldCache {
                receiver: data_shape.raw(),
                holder: NO_FIELD_HOLDER,
                slot,
                holder_id: NO_FIELD_HOLDER_LAYOUT,
            },
        );
    }

    /// Records the add entry of a store that added `atom` from `shape` (`record_added_field`),
    /// where the new slot is the one `shape` appends and neither shape is a dictionary.
    fn record_store_add(
        &mut self,
        site: usize,
        atom: Atom,
        (added, shape, layout): (bool, ShapeId, LayoutId),
        (data_shape, slot): (ShapeId, SlotIndex),
        add_prototype_guard: Option<AddPrototypeGuard>,
    ) {
        if added
            && data_shape != shape
            && slot.index() == self.shapes[shape.index()].storage_len()
            && !self.shape_is_dictionary(shape)
            && let Some(prototype_guard) = add_prototype_guard
        {
            self.record_added_field(
                site,
                atom,
                (shape, layout),
                data_shape,
                slot,
                &prototype_guard,
            );
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn try_cached_field_add(
        &mut self,
        object: Value,
        atom: Atom,
        shape: ShapeId,
        link: ProtoLink,
        value: Value,
        site: usize,
    ) -> bool {
        // The caller proved `object` an extensible ordinary object of `shape` whose prototype
        // `link` names.
        let Some((set, cache, proved)) = self.field_add_entry_for(site, shape, atom, link) else {
            return false;
        };
        let (target_shape, slot, transition) = (
            cache.target_shape,
            SlotIndex::from_word(u32::from(cache.slot)),
            cache.transition(),
        );
        if !proved && !self.prove_field_add_chain(set, shape, atom, link) {
            return false;
        }
        // An object record outside dictionary storage, whose exact shape is the entry's source
        // (`proved_field_add_hit`), takes the add as the proved hit does (`add_by_transition`):
        // the staged row, the plain or reserved append, else the moving add
        // `apply_cached_field_add` makes.
        let Some(record_id) = object
            .direct_object_index()
            .filter(|&id| self.heap.object_record_by_id(id).exact_shape() == shape)
        else {
            self.apply_cached_field_add(object, atom, shape, target_shape, slot, value);
            return true;
        };
        debug_assert_eq!(slot.index(), self.shapes[shape.index()].storage_len());
        self.add_by_transition(object, record_id, atom, transition, value);
        true
    }

    /// The add entry of cache site index `site` for receivers of `shape` adding `atom`, with
    /// the index of the site's set.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn field_add_entry(
        &self,
        site: usize,
        shape: ShapeId,
        atom: Atom,
    ) -> Option<(usize, FieldAddCache)> {
        // SAFETY: compiler-produced sites index exactly-sized cache vectors; every non-sentinel
        // index was installed together with its set.
        let set = unsafe { self.field.add_indices.get_unchecked(site) };
        if set == NO_FIELD_ADD_SET {
            return None;
        }
        let set = set as usize;
        let tables = self.field.tables.borrow();
        let cache = unsafe { tables.add_sets.get_unchecked(set) }.find(shape, atom)?;
        Some((set, cache))
    }

    /// `field_add_entry` for a receiver whose prototype `link` names: the entry whose chain
    /// proof holds for it where the site keeps one, and whether it holds (`FieldAddCacheSet::find_for`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn field_add_entry_for(
        &self,
        site: usize,
        shape: ShapeId,
        atom: Atom,
        link: ProtoLink,
    ) -> Option<(usize, FieldAddCache, bool)> {
        // SAFETY: as `field_add_entry`'s.
        let set = unsafe { self.field.add_indices.get_unchecked(site) };
        if set == NO_FIELD_ADD_SET {
            return None;
        }
        let set = set as usize;
        let tables = self.field.tables.borrow();
        let (cache, proved) =
            unsafe { tables.add_sets.get_unchecked(set) }.find_for(shape, atom, link)?;
        Some((set, cache, proved))
    }

    /// Adds `atom` to `object` of `shape` at `slot` by a cached transition to `target_shape`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn apply_cached_field_add(
        &mut self,
        object: Value,
        atom: Atom,
        shape: ShapeId,
        target_shape: ShapeId,
        slot: SlotIndex,
        value: Value,
    ) {
        debug_assert_eq!(slot.index(), self.shapes[shape.index()].storage_len());
        let before = self.prototype_mutations_before_add();
        self.heap
            .record_property_add_at(object, slot, value, target_shape);
        self.sync_prototype_nil_invalidation(&[PropertyKey::String(atom)], before);
    }
}
