//! How an object's shape changes: a property added, redefined or deleted moves it along the shape
//! transition tree (`transition_shape`), and deleting the property it just added returns it to the
//! shape it had.

use super::*;
use quench_edge::ShapeId;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn transition_shape(&mut self, shape: ShapeId, atom: Atom) -> ShapeId {
        self.transition_property_shape(shape, PropertyKey::string(atom))
    }
    #[quench_macros::test_visible]
    pub(in crate::vm) fn transition_property_shape(&mut self, shape: ShapeId, key: PropertyKey) -> ShapeId {
        self.transition_data_property_shape(shape, key, DEFAULT_DATA_ATTRIBUTES)
    }
    /// Layout-only callers need no store.
    #[inline]
    pub fn transition_data_property_shape(
        &mut self,
        shape: ShapeId,
        key: PropertyKey,
        attributes: DataAttributes,
    ) -> ShapeId {
        self.transition_slot_shape(shape, key, AddAttributes::data(attributes)).0
    }

    /// The same add determines the destination shape and its physical slot.
    /// A descriptor or dictionary transition preserves that slot.
    #[inline(never)]
    pub(in crate::vm) fn transition_slot_shape(
        &mut self,
        shape: ShapeId,
        key: PropertyKey,
        attributes: AddAttributes,
    ) -> (ShapeId, SlotIndex) {
        debug_assert!(
            self.walked_property_shape_slot(shape, key).is_none(),
            "a shape gains only keys it lacks"
        );
        let slot = SlotIndex::from_word(self.shapes[shape.index()].storage_len);
        let transition = ShapeTransition::Add { key, slot, attributes };
        (self.project_transition(shape, transition), slot)
    }

    #[inline(never)]
    pub(in crate::vm) fn append_cached_shape_transition(
        &mut self,
        shape: ShapeId,
        transition: ShapeTransition,
    ) -> ShapeId {
        self.project_transition(shape, transition)
    }

    /// One projection for known adds and general edits. Keeping the add visible
    /// here lets the compiler specialize the cache key and storage increment
    /// once for every property producer, including declared record layouts.
    #[inline(always)]
    fn project_transition(
        &mut self,
        shape: ShapeId,
        transition: ShapeTransition,
    ) -> ShapeId {
        if crate::vm::shape_lookup::is_owned(&self.shapes[shape.index()])
            && let Some(next) = self.owned_dictionary_edit(shape, transition)
        {
            return next;
        }
        let vacant = match self.shape.transitions.entry(&self.shapes, shape, transition) {
            Ok(next) => {
                self.carry_lookup_index(shape, next);
                return next;
            }
            Err(vacant) => vacant,
        };
        let next_storage_len =
            transition_storage_len(transition, self.shapes[shape.index()].storage_len());
        self.append_transition_shape(shape, vacant, transition, next_storage_len)
    }
    /// The shape an object of `shape` had before `shape` added `key` at `slot`, its last slot,
    /// when deleting `key` can return the object to it: a plain add from an ordinary shape,
    /// then only redefinitions of that slot (a table accessor is added as data, then given its
    /// descriptor).
    fn shape_before_last_add(
        &self,
        shape: ShapeId,
        key: PropertyKey,
        slot: SlotIndex,
    ) -> Option<ShapeId> {
        let mut added_shape = shape;
        while let ShapeTransition::Descriptor {
            slot: redefined, ..
        } = self.shapes[added_shape.index()].transition
        {
            let parent = self.shapes[added_shape.index()].parent()?;
            if redefined != slot
                || self.shapes[parent.index()].storage_len()
                    != self.shapes[added_shape.index()].storage_len()
            {
                return None;
            }
            added_shape = parent;
        }
        let ShapeTransition::Add {
            key: added,
            slot: added_slot,
            ..
        } = self.shapes[added_shape.index()].transition
        else {
            return None;
        };
        let parent = self.shapes[added_shape.index()].parent()?;
        (added == key
            && added_slot == slot
            && self.shape_appends_one_slot(parent, added_shape))
        .then_some(parent)
    }

    /// Returns `object` to the shape `parent` it had before its last add of `key`: transient keys
    /// added and deleted in turn (an object used as a stack of entries) fork no shapes.
    fn return_to_shape_before_add(&mut self, object: Value, key: PropertyKey, parent: ShapeId) {
        let data = self
            .object_data(object)
            .expect("object survived property deletion");
        let kept = self.shapes[parent.index()].storage_len();
        if !crate::value_vec::ValueArena::drops_last_in_place(
            data.properties(&self.heap.extras_arena),
            kept + 1,
        ) {
            // The shorter length names a smaller arena range, so the values move to one;
            // the object owns the same edges, which its write barrier already logged.
            let values = (0..kept)
                .map(|index| {
                    self.heap
                        .property_get(data, index)
                        .unwrap_or(Value::DELETED)
                })
                .collect::<Vec<_>>();
            self.heap
                .initialize_object_properties(object, parent, &values);
        }
        self.heap.set_object_shape(object, parent);
        self.reconfigure_function_name(object, key);
    }

    pub(in crate::vm) fn delete_shape_property(&mut self, object: Value, key: PropertyKey) {
        self.delete_shape_key(object, key);
    }

    /// The delete `delete_shape_property` makes, which settles the prototype changes it queues.
    fn delete_shape_key(&mut self, object: Value, key: PropertyKey) {
        let Some(shape) = self.object_data(object).map(Object::shape) else {
            return;
        };
        let Some(slot) = self.property_shape_slot(shape, key) else {
            return;
        };
        if let Some(parent) = self.shape_before_last_add(shape, key, slot) {
            return self.return_to_shape_before_add(object, key, parent);
        }
        let next_id = self.append_cached_shape_transition(
            shape,
            ShapeTransition::Delete {
                key,
                slot,
            },
        );
        self.heap.set_object_shape(object, next_id);
        self.pack_owned_dictionary(object, next_id);
        self.reconfigure_function_name(object, key);
    }
}

/// The storage length of the shape `transition` makes from one of `storage_len`: an add takes a slot.
fn transition_storage_len(transition: ShapeTransition, storage_len: usize) -> usize {
    match transition {
        ShapeTransition::Add { .. } => storage_len
            .checked_add(1)
            .filter(|length| u32::try_from(*length).is_ok())
            .expect("object property storage exhausted"),
        ShapeTransition::Descriptor { .. }
        | ShapeTransition::Delete { .. }
        | ShapeTransition::FunctionName { .. }
        | ShapeTransition::FunctionNameReconfigured
        | ShapeTransition::FunctionLengthReconfigured
        | ShapeTransition::Constructed { .. } => storage_len,
        ShapeTransition::Root | ShapeTransition::Vacant | ShapeTransition::Dictionary { .. } => {
            unreachable!("cached shape transitions are adds, deletions, descriptors or metadata")
        }
    }
}
