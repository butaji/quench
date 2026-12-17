//! Field add hits: proved adds, transitions into a new shape and wide run layouts.

use super::*;
use crate::staged::Form;
use quench_edge::{ShapeId, LayoutId};

impl Vm {
    /// The add `cached_field_add_hit` makes for a lane: an ordinary record's cached add,
    /// without the specialization test (`Vm::admits_in_lane`) or the store probe before it. The
    /// caller proved `atom` eligible (`field_add_atom_eligible`) for the site.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn primary_field_add_hit(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        debug_assert!(self.specialized_operations_enabled(p) && self.field_add_atom_eligible(atom));
        let Some(data) = self.heap.object_record(object) else {
            return false;
        };
        if !self.object_admits_cached_add(data) {
            return false;
        }
        let (shape, link) = (data.shape(), data.proto_link());
        let site = self.field_cache_index(site);
        self.try_cached_field_add(object, atom, shape, link, value, site)
    }

    /// `primary_field_add_hit` while the site's entry for the receiver's shape holds its
    /// chain proof (`prove_field_add_chain`), for a receiver
    /// that is an object record: no walk, and a plain append (`Object::admits_plain_append`)
    /// the write barrier does not log makes no call, so a lane handler inlining it keeps its
    /// common path short; an add whose storage moves is made out of line
    /// (`Heap::record_property_add_moving`) and may allocate. `false` changes nothing and
    /// leaves the add to `primary_field_add_hit`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn proved_field_add_hit(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        let receiver = self.heap.object_record_by_id(record_id);
        let index = self.field_cache_index(site);
        let transition = match self.steady_add_transition(index, atom, receiver) {
            Some(transition) => transition,
            None => match self.proved_add_transition(index, atom, record_id) {
                Some(transition) => transition,
                None => return false,
            },
        };
        self.add_by_transition(object, record_id, atom, transition, value);
        true
    }

    /// The transition of a steady site's add (`proved_field_add_hit`): the site's first entry,
    /// recorded from a receiver of exactly `receiver`'s layout. The layout holds the exact shape,
    /// the prototype link and the integrity and exotic bits the entry was recorded with, so its
    /// one compare is the shape lookup and the receiver's admission (`Object::admits_cached_add`);
    /// the proof names the entry's prototype link (`FieldAddCache::proved_for`), since an entry
    /// proved again for another prototype keeps its layouts.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn steady_add_transition(
        &self,
        site: usize,
        atom: Atom,
        receiver: &Object,
    ) -> Option<Transition> {
        // SAFETY: as `field_add_entry`'s.
        let set = unsafe { self.field.add_indices.get_unchecked(site) };
        if set == NO_FIELD_ADD_SET {
            return None;
        }
        // SAFETY: as `field_add_entry`'s; an empty set's first entry names no atom.
        let first = unsafe { self.field.tables.borrow().add_sets.get_unchecked(set as usize).first };
        (first.layouts[0] == receiver.layout_id()
            && first.atom == atom
            && first.proved_for(receiver.proto_link())
            && !(self.meta_newindex_installed() && self.has_metatable(receiver)))
        .then(|| first.transition())
    }

    /// The transition of the add entry of cache site index `site` that `proved_field_add_hit`
    /// takes for receiver record `record_id` past the steady one: the entry for its exact shape
    /// and `atom`, whose chain proof holds for its prototype link, for a receiver that admits a
    /// cached add, after the entry adopts the receiver's wide run layout
    /// (`adopts_wide_run_layout`).
    #[cold]
    #[inline(never)]
    fn proved_add_transition(
        &mut self,
        site: usize,
        atom: Atom,
        record_id: u32,
    ) -> Option<Transition> {
        let receiver = self.heap.object_record_by_id(record_id);
        let (link, shape, layout) = (
            receiver.proto_link(),
            receiver.exact_shape(),
            receiver.layout_id(),
        );
        let (_, cache, proved) = self.field_add_entry_for(site, shape, atom, link)?;
        if !proved || !self.object_admits_cached_add(receiver) {
            return None;
        }
        let transition = cache.transition();
        if layout != transition.layouts[0] && Self::adopts_wide_run_layout(layout, transition) {
            self.adopt_wide_run_add_layouts(site, shape, atom, Some(link), layout);
        }
        Some(transition)
    }

    /// The add of `value` to `object`, the direct object record `record_id` the caller admitted
    /// (`Object::admits_cached_add`), along the cached `transition`: the staged add row first
    /// (`staged::add`, which proves the before-shape and plain storage and needs no call), then,
    /// where the store gate is closed (slot representations are tracked, or the barrier would log
    /// the value), the plain append that observes the write, then the append into a learned
    /// receiver's reserved run past its length's class (`Heap::record_property_append_reserved`,
    /// `preshaped_receiver`), else the add that moves storage or allocates
    /// (`Heap::record_property_add_moving`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn add_by_transition(
        &mut self,
        object: Value,
        record_id: u32,
        atom: Atom,
        transition: Transition,
        value: Value,
    ) {
        let before = self.prototype_mutations_before_add();
        self.add_by_transition_step(object, record_id, transition, value);
        self.sync_prototype_nil_invalidation(&[PropertyKey::String(atom)], before);
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn add_by_transition_step(
        &mut self,
        object: Value,
        record_id: u32,
        transition: Transition,
        value: Value,
    ) {
        // A transition whose form fits no storage in place (`Transition::form`) is decided at the
        // site: neither the row nor a plain append can take it, only a reserved run or a move.
        let Some(form) = transition.form() else {
            return self.add_by_reserve_or_move(object, record_id, transition, value);
        };
        // SAFETY: `record_id` names the live record of `object`; the row proves the rest.
        if unsafe { concrete_add_property(&mut self.heap, record_id, transition, form, value) } {
            return;
        }
        self.add_by_transition_fallback(object, record_id, transition, value);
    }

    /// `add_by_transition` once the staged add row declines: the add where the store gate is
    /// closed, else the append or move of `add_by_append_or_move`.
    #[cold]
    #[inline(never)]
    fn add_by_transition_fallback(
        &mut self,
        object: Value,
        record_id: u32,
        transition: Transition,
        value: Value,
    ) {
        // A learned receiver's first add: its values are in its reserved run, not the inline
        // slots the slot's form names.
        if self.add_by_reserved_row(record_id, transition, value) {
            return;
        }
        // Where slot observation closed the gate but the after-shape's slot already holds the value's
        // type, the observation sees nothing: the same row, gated by the barrier's log alone.
        if self.heap.add_observation_holds(transition.after, usize::from(transition.slot), value)
            // SAFETY: as above.
            && unsafe { concrete_add_property_held(&mut self.heap, record_id, transition, value) }
        {
            // The departure from the before-shape, which code holding that shape stable reads (`Object::set_shape`).
            self.heap
                .note_shape_departure(transition.before, transition.after);
            return;
        }
        self.add_by_append_or_move(object, record_id, transition, value);
    }

    /// The plain append, else `add_by_reserve_or_move`.
    fn add_by_append_or_move(
        &mut self,
        object: Value,
        record_id: u32,
        transition: Transition,
        value: Value,
    ) {
        let (slot, shape) = (usize::from(transition.slot), transition.after);
        if self
            .heap
            .object_record_by_id(record_id)
            .admits_plain_append(slot, value)
            && self
                .heap
                .record_property_append_plain(record_id, slot, value, shape)
        {
            return;
        }
        self.add_by_reserve_or_move(object, record_id, transition, value);
    }

    /// The staged add row (`concrete_add_property`) into the run reserved for a learned receiver
    /// (`Heap::reserve_receiver_run`), whose reservation has the room the slot's own form
    /// (`Transition::form`) cannot promise: a flat store and the after-layout's id, as every row
    /// add makes, where the append would derive the record's layout again. `false` changes
    /// nothing: no reservation's room, or a row that declines.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn add_by_reserved_row(
        &mut self,
        record_id: u32,
        transition: Transition,
        value: Value,
    ) -> bool {
        self.heap
            .record_admits_reserved_append(record_id, usize::from(transition.slot))
            // SAFETY: `record_id` names the live record the caller admitted; the row proves the rest.
            && unsafe {
                concrete_add_property(&mut self.heap, record_id, transition, Form::Arena, value)
            }
    }

    /// The append into a learned receiver's reserved run, by the row where it admits the add,
    /// else the add that moves the run (`Heap::record_property_add_moving`) and reserves the size
    /// the shape tree predicts for it, so the object's next adds append in place rather than move
    /// it again.
    fn add_by_reserve_or_move(
        &mut self,
        object: Value,
        record_id: u32,
        transition: Transition,
        value: Value,
    ) {
        let (slot, shape) = (usize::from(transition.slot), transition.after);
        if self.add_by_reserved_row(record_id, transition, value)
            || self
                .heap
                .record_property_append_reserved(record_id, slot, value, shape)
        {
            return;
        }
        let want = self.predicted_run_capacity(shape, slot + 1);
        self.heap
            .record_property_add_moving(object, slot, value, shape, want);
    }

    /// `define_field_cached`'s hit inline, for an object record: the site's add entry for its
    /// exact shape and `atom` proves the key absent, and a define never consults the
    /// prototype chain, so no chain proof applies; the receiver admits it as
    /// `ordinary_define_shape` does. A plain append makes no call, as in
    /// `proved_field_add_hit`. `false` changes nothing and leaves the define to
    /// `define_field_cached`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    /// The write of `value` over the field `atom` that `object`, a receiver no code has seen yet,
    /// already holds as a default data property (a preshaped constant field, or an earlier
    /// initializer store's): what a later define or store of it makes there, the slot's plain
    /// value write. `false` where it holds no such field.
    pub fn held_field_write(&mut self, object: Value, atom: Atom, value: Value) -> bool {
        let Some(shape) = self.object_data(object).map(|data| data.shape()) else {
            return false;
        };
        let Some(slot) = self.shape_slot(shape, atom) else {
            return false;
        };
        let writes = self.shape_slot_attributes(shape, slot) == Some(DEFAULT_SHAPE_ATTRIBUTES);
        if writes {
            self.heap.property_set(object, slot.index(), value);
        }
        writes
    }

    pub fn proved_field_define_hit(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
        site: u16,
    ) -> bool {
        self.proved_field_define(object, atom, value, site)
    }

    /// The define `proved_field_define_hit` makes, which settles the prototype changes it queues.
    fn proved_field_define(&mut self, object: Value, atom: Atom, value: Value, site: u16) -> bool {
        let Some(record_id) = object.direct_object_index() else {
            return false;
        };
        let receiver = self.heap.object_record_by_id(record_id);
        if !self.receiver_admits_cached_add(receiver) {
            return false;
        }
        let (shape, layout) = (receiver.exact_shape(), receiver.layout_id());
        // A define of a name the receiver's shape already holds as a default data property
        // (`record_field_define_overwrite`) is CreateDataProperty's plain value write: an object
        // update's `{...state, n}` overwrites the copied `n`.
        let overwrite = self.field_cache_entry(site);
        if overwrite.holder == NO_FIELD_HOLDER && overwrite.receiver == shape.raw() {
            self.heap
                .property_set(object, overwrite.slot.index(), value);
            return true;
        }
        self.proved_add_hit(object, record_id, atom, value, site, (shape, layout))
    }

    /// Whether a receiver's extras and kind admit a cached add: boxed primitive, stack and error
    /// data live in the extras, which most receivers lack.
    fn receiver_admits_cached_add(&self, receiver: &Object) -> bool {
        self.object_admits_cached_add(receiver)
            && !(receiver.has_extras()
                && (receiver.boxed_primitive(&self.heap.extras_arena).is_some()
                    || receiver.stack_data(&self.heap.extras_arena).is_some()
                    || receiver.has_error_data(&self.heap.extras_arena)))
    }

    /// The add entry of `site` for a receiver of `(shape, layout)` that `proved_field_define_hit`
    /// takes as a transition: the add itself, after the layouts of a wide run receiver adopt it.
    fn proved_add_hit(
        &mut self,
        object: Value,
        record_id: u32,
        atom: Atom,
        value: Value,
        site: u16,
        (shape, layout): (ShapeId, LayoutId),
    ) -> bool {
        let Some((_, cache)) = self.field_add_entry(self.field_cache_index(site), shape, atom)
        else {
            return false;
        };
        let transition = cache.transition();
        if layout != transition.layouts[0] && Self::adopts_wide_run_layout(layout, transition) {
            self.adopt_wide_run_add_layouts(
                self.field_cache_index(site),
                shape,
                atom,
                None,
                layout,
            );
        }
        self.add_by_transition(object, record_id, atom, transition, value);
        true
    }

    /// Whether an add entry whose `transition` a receiver of another `layout` hit moves to
    /// that receiver's layouts (`adopt_wide_run_add_layouts`): the receiver's values are in a
    /// wide arena run, as a learned receiver's are (`preshaped_receiver`), and the entry
    /// recorded other storage, as its constructor's first receiver, made before the count was
    /// learned, had. One way only, so receivers of both kinds never move the entry back and
    /// forth.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn adopts_wide_run_layout(layout: LayoutId, transition: Transition) -> bool {
        Object::layout_is_wide_run(layout) && !Object::layout_is_wide_run(transition.layouts[0])
    }

    /// Moves the add entry of cache site index `site` for receivers of `shape` adding `atom`
    /// (for an adding store, the one whose chain proof holds for prototype `link`) to the
    /// layouts of a receiver of `layout`, where it adopts them (`adopts_wide_run_layout`). The
    /// staged add row (`add_by_transition`), which guards the layout it recorded, then takes the
    /// learned receivers' adds; any other receiver's take the plain or moving add, as every add
    /// the row leaves.
    #[cold]
    #[inline(never)]
    fn adopt_wide_run_add_layouts(
        &mut self,
        site: usize,
        shape: ShapeId,
        atom: Atom,
        link: Option<ProtoLink>,
        layout: LayoutId,
    ) {
        let set = self.field.add_indices.get(site);
        if set == NO_FIELD_ADD_SET {
            return;
        }
        let mut tables = self.field.tables.borrow_mut();
        let set = &mut tables.add_sets[set as usize];
        let Some(index) = set
            .matching(shape, atom)
            .find(|&index| link.is_none_or(|link| set.entry(index).proved_for(link)))
        else {
            return;
        };
        let entry = set.entry_mut(index);
        if Self::adopts_wide_run_layout(layout, entry.transition()) {
            entry.layouts = Object::add_layouts(layout, entry.target_shape);
        }
    }

    /// The add `atom`'s site recorded that compiled code may run (`staged::add::site_add`): a define's
    /// (`chained` false) needs no chain proof, an adding store's needs the entry whose prototype chain
    /// is proved (`FieldAddCache::proved`), whose link the code then tests per receiver and
    /// whose proof it holds as a Stable fact. `None` where the site recorded none.
    pub fn native_field_add(&self, site: u16, atom: Atom, chained: bool) -> Option<AddSite> {
        let set = self.field.add_indices.get(self.field_cache_index(site));
        if set == NO_FIELD_ADD_SET {
            return None;
        }
        let tables = self.field.tables.borrow();
        tables.add_sets[set as usize]
            .entries()
            .filter(|cache| cache.atom == atom)
            .filter(|cache| !chained || cache.proved.is_some())
            .map(|cache| AddSite {
                transition: cache.transition(),
                link: chained.then_some(cache.proved).flatten().map(ProtoLink::bits),
                depth: cache.prototype_depth,
            })
            .next()
    }

    /// Whether the site has recorded a cached property add (`try_cached_field_add`).
    #[inline]
    pub fn field_site_adds(&self, site: u16) -> bool {
        self.field.add_indices.get(self.field_cache_index(site)) != NO_FIELD_ADD_SET
    }
}
