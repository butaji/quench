//! Heap access: object record lookup.

use super::*;
use crate::heap::ElementArena;
use quench_edge::ShapeId;

impl Heap {
    /// Return live JavaScript objects whose internal prototype chain contains `prototype`.
    /// The caller is responsible for collecting first when it needs only currently reachable
    /// objects. Prototypes are read from heap object records directly, so Proxy traps are not
    /// invoked during this heap query.
    pub(crate) fn objects_with_prototype(&self, prototype: Value) -> Vec<Value> {
        let mut objects = Vec::new();
        self.for_each_live_value(|candidate| {
            if self.prototype_chain_contains(candidate, prototype) {
                objects.push(candidate);
            }
        });
        objects
    }

    /// Whether `prototype` appears on `object`'s internal prototype chain, read from heap
    /// records without invoking Proxy traps; a cyclic or non-object chain ends the walk.
    pub(super) fn prototype_chain_contains(&self, object: Value, prototype: Value) -> bool {
        let Some(mut current) = self.object(object).map(Object::proto) else {
            return false;
        };
        // Brent's cycle test: `saved` is restored to the current link at each power of two, so
        // a chain that returns to it is cyclic. Every link is compared before it is left.
        let (mut saved, mut power, mut taken) = (current, 1_usize, 0_usize);
        loop {
            if current == prototype {
                return true;
            }
            if current.is_null() || current.is_undefined() {
                return false;
            }
            let Some(object) = self.object(current) else {
                return false;
            };
            current = object.proto();
            if current == saved {
                return false;
            }
            taken += 1;
            if taken == power {
                saved = current;
                power *= 2;
                taken = 0;
            }
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn object(&self, value: Value) -> Option<&Object> {
        if let Some(record_id) = value.direct_object_index() {
            // SAFETY: a direct-object Value is only created after the
            // ObjectRecord is initialized, and records retire after weak pruning.
            return Some(unsafe { self.object_records.get_live(record_id) });
        }
        if let Some(record_id) = value.direct_array_index() {
            // SAFETY: a direct-array Value names an initialized array record.
            return Some(unsafe { self.array_records.get_live(record_id) });
        }
        if let Some(record_id) = value.direct_function_index() {
            // SAFETY: a direct-function Value names an initialized function record.
            return Some(&unsafe { self.function_records.get_live(record_id) }.object);
        }
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: a direct-promise Value names an initialized promise record.
            return Some(&unsafe { self.promise_records.get_live(record_id) }.object);
        }
        if let Some(record_id) = value.direct_iterator_index() {
            // SAFETY: a direct-iterator Value names an initialized iterator record.
            return Some(&unsafe { self.iterator_records.get_live(record_id) }.object);
        }
        if let Some(record_id) = value.direct_collection_index() {
            // SAFETY: a direct-collection Value names an initialized collection record.
            return Some(&unsafe { self.collection_records.get_live(record_id) }.object);
        }
        self.get(value)?.object()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn object_mut(&mut self, value: Value) -> Option<&mut Object> {
        if let Some(record_id) = value.direct_object_index() {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            let object = unsafe { self.object_records.get_live_mut(record_id) };
            widen_narrow_run(
                object,
                &mut self.properties,
                &mut self.extras_arena,
                &mut self.element_arena,
            );
            return Some(object);
        }
        self.object_mut_other(value)
    }

    /// `object_mut` for a value that is not a direct object record: a legacy slot, or a
    /// record of another family.
    #[inline]
    fn object_mut_other(&mut self, value: Value) -> Option<&mut Object> {
        match value.heap_reference()? {
            HeapReference::LegacySlot(_) => self.get_mut(value)?.object_mut(),
            reference => self.record_object_mut(reference),
        }
    }

    /// The object of a record of a family other than the object records (`object_mut`
    /// widens an object record's narrow run itself).
    #[inline]
    fn record_object_mut(&mut self, reference: HeapReference) -> Option<&mut Object> {
        // SAFETY: a record reference names a live record; `&mut self` is exclusive.
        unsafe {
            match reference {
                HeapReference::ArrayRecord(record_id) => {
                    Some(self.array_records.get_live_mut(record_id))
                }
                HeapReference::FunctionRecord(record_id) => {
                    Some(&mut self.function_records.get_live_mut(record_id).object)
                }
                HeapReference::PromiseRecord(record_id) => {
                    Some(&mut self.promise_records.get_live_mut(record_id).object)
                }
                HeapReference::IteratorRecord(record_id) => {
                    Some(&mut self.iterator_records.get_live_mut(record_id).object)
                }
                HeapReference::CollectionRecord(record_id) => {
                    Some(&mut self.collection_records.get_live_mut(record_id).object)
                }
                HeapReference::SymbolRecord(_)
                | HeapReference::V128Record(_)
                | HeapReference::LegacySlot(_)
                | HeapReference::ObjectRecord(_)
                | HeapReference::StringRecord(_)
                | HeapReference::AwaitRecord(_)
                | HeapReference::EnvironmentRecord(_)
                | HeapReference::WasmGcRecord(_) => None,
            }
        }
    }

    /// `object_mut` for a store of `stored`: the write barrier applies only when `stored`
    /// is a heap reference.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn object_store_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut Object> {
        if let Some(record_id) = value.direct_object_index() {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            // A narrow run stays: the stores that borrow this way (`property_set`) take a
            // narrow value in place and widen the run for any other.
            return Some(unsafe { self.object_records.get_live_mut_storing(record_id, stored) });
        }
        self.object_store_mut_other(value, stored)
    }

    /// `object_store_mut` for a value that is not a direct object record: a legacy slot, or a
    /// record of another family.
    #[inline]
    fn object_store_mut_other(&mut self, value: Value, stored: Value) -> Option<&mut Object> {
        match value.heap_reference()? {
            HeapReference::LegacySlot(_) => self.get_mut_storing(value, stored)?.object_mut(),
            reference => self.record_object_store_mut(reference, stored),
        }
    }

    /// The object of a record of a family other than the object records, past the barrier
    /// `stored` needs (`object_store_mut` handles an object record itself).
    #[inline]
    fn record_object_store_mut(
        &mut self,
        reference: HeapReference,
        stored: Value,
    ) -> Option<&mut Object> {
        match reference {
            // SAFETY: a record reference names a live record; `&mut self` is exclusive.
            HeapReference::ArrayRecord(id) => {
                Some(unsafe { self.array_records.get_live_mut_storing(id, stored) })
            }
            _ => self.held_object_store_mut(reference, stored),
        }
    }

    /// `record_object_store_mut` for a record whose object is a field of the record.
    #[inline]
    fn held_object_store_mut(
        &mut self,
        reference: HeapReference,
        stored: Value,
    ) -> Option<&mut Object> {
        // SAFETY: a record reference names a live record; `&mut self` is exclusive.
        Some(unsafe {
            match reference {
                HeapReference::FunctionRecord(id) => {
                    &mut self
                        .function_records
                        .get_live_mut_storing(id, stored)
                        .object
                }
                HeapReference::PromiseRecord(id) => {
                    &mut self.promise_records.get_live_mut_storing(id, stored).object
                }
                HeapReference::IteratorRecord(id) => {
                    &mut self
                        .iterator_records
                        .get_live_mut_storing(id, stored)
                        .object
                }
                HeapReference::CollectionRecord(id) => {
                    &mut self
                        .collection_records
                        .get_live_mut_storing(id, stored)
                        .object
                }
                _ => return None,
            }
        })
    }

    /// `object_mut` with the property arena, borrowed apart so a caller can grow an owner's
    /// storage in one lookup. A legacy owner passes the generational write barrier first.
    pub(in crate::heap) fn object_and_arena_mut(
        &mut self,
        value: Value,
    ) -> Option<(&mut Object, &mut ValueArena, &mut ExtrasArena)> {
        self.object_arenas_mut(value)
            .map(|(object, properties, extras, _)| (object, properties, extras))
    }

    /// The object of `value` with every arena it may touch, borrowed apart: the property,
    /// extras and element arenas are disjoint fields, so all borrows may coexist. A legacy
    /// owner passes the generational write barrier first. Arrays take their record and its
    /// element run from this one lookup.
    pub(in crate::heap) fn object_arenas_mut(
        &mut self,
        value: Value,
    ) -> Option<(&mut Object, &mut ValueArena, &mut ExtrasArena, &mut ElementArena)> {
        let reference = value.heap_reference()?;
        if let HeapReference::LegacySlot(index) = reference {
            self.remember(index as usize);
            let object = self
                .slots
                .get_mut(index as usize)?
                .cell
                .as_mut()?
                .object_mut()?;
            return Some((
                object,
                &mut self.properties,
                &mut self.extras_arena,
                &mut self.element_arena,
            ));
        }
        self.record_object_arenas(reference)
    }

    /// The object of a record reference with the property arena: the record tables and the
    /// arena are disjoint fields, so both borrows may coexist.
    fn record_object_arenas(
        &mut self,
        reference: HeapReference,
    ) -> Option<(&mut Object, &mut ValueArena, &mut ExtrasArena, &mut ElementArena)> {
        let properties = &mut self.properties;
        let extras = &mut self.extras_arena;
        let elements = &mut self.element_arena;
        // SAFETY: record references name live records; `&mut self` is exclusive.
        let object: &mut Object = unsafe {
            match reference {
                HeapReference::ObjectRecord(id) => self.object_records.get_live_mut(id),
                HeapReference::ArrayRecord(id) => self.array_records.get_live_mut(id),
                HeapReference::FunctionRecord(id) => {
                    &mut self.function_records.get_live_mut(id).object
                }
                HeapReference::PromiseRecord(id) => {
                    &mut self.promise_records.get_live_mut(id).object
                }
                HeapReference::IteratorRecord(id) => {
                    &mut self.iterator_records.get_live_mut(id).object
                }
                HeapReference::CollectionRecord(id) => {
                    &mut self.collection_records.get_live_mut(id).object
                }
                _ => return None,
            }
        };
        Some((object, properties, extras, elements))
    }

    #[quench_macros::test_visible]
    /// Changes a published object's shape, retiring target-shape readers first.
    pub(crate) fn set_object_shape(&mut self, value: Value, shape: ShapeId) {
        let (object, arena, extras) = self
            .object_and_arena_mut(value)
            .expect("shape owner is an object");
        object.set_shape(shape, arena, extras);
    }

    /// A detached object may be a clone of a published one; notify conservatively.
    pub(crate) fn set_detached_object_shape(&mut self, object: &mut Object, shape: ShapeId) {
        object.set_shape(shape, &mut self.properties, &mut self.extras_arena);
    }

    /// Logs `owner` for the reference-capable field store it admits (`Vm::log_self_store`):
    /// the write barrier of a store into `owner` itself, with no slot written.
    #[inline]
    pub(crate) fn log_self_store(&mut self, owner: Value) -> Option<()> {
        self.object_store_mut(owner, owner).map(drop)
    }

    /// Records the depth of the window that an `arguments` object's element writes find their
    /// parameter at (`Object::set_window_depth`).
    pub(crate) fn set_arguments_window_depth(&mut self, arguments: Value, depth: usize) {
        if let Some(mut edge) = self.object_mutation(arguments) {
            edge.set_window_depth(depth);
        }
    }

    /// Sets the internal prototype of `value`, notifying what depends on its layout.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_object_proto(&mut self, value: Value, proto: Value) -> Option<()> {
        let (object, _, extras, elements) = self.widened_object_arenas(value)?;
        object.mutation(extras, elements).set_prototype(proto);
        Some(())
    }

    /// Sets whether the object `value` is extensible (`Mutation::set_integrity`).
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_object_extensible(&mut self, value: Value, extensible: bool) -> Option<()> {
        let (object, _, extras, elements) = self.widened_object_arenas(value)?;
        object
            .mutation(extras, elements)
            .set_integrity(crate::heap::mutation::Integrity::Extensible(extensible));
        Some(())
    }

    /// Makes the object `value` a module namespace with `bindings`, with no prototype and
    /// non-extensible (the namespace shape a module namespace test builds).
    #[cfg(any(test, feature = "test-support"))]
    pub fn make_module_namespace(
        &mut self,
        value: Value,
        bindings: Vec<(Atom, crate::vm::program_store::ProgramId, u16)>,
    ) -> Option<()> {
        let (object, _, extras, elements) = self.widened_object_arenas(value)?;
        object.mutation(extras, elements).set_prototype(Value::NULL);
        object.set_module_namespace(extras, elements);
        object.set_module_bindings(extras, elements, bindings);
        object
            .mutation(extras, elements)
            .set_integrity(crate::heap::mutation::Integrity::Extensible(false));
        Some(())
    }

    /// The Map and Set record reservation's base (`NATIVE_COLLECTION_LAYOUT`), where reserved.
    #[inline]
    pub fn collection_record_base(&self) -> Option<*const u8> {
        self.collection_records
            .base_ptr()
            .map(|base| base.cast::<u8>())
    }

    /// An ordinary object (an object record, or a promise, whose internal slots change no
    /// object operation). Ordinary objects are always records, so there is no legacy-slot fallback.
    #[inline]
    pub fn ordinary_object(&self, value: Value) -> Option<&Object> {
        match self.object_record(value) {
            Some(object) => Some(object),
            None => match self.promise(value) {
                Some(promise) => Some(&promise.object),
                None => None,
            },
        }
    }

    #[inline]
    pub fn object_record(&self, value: Value) -> Option<&Object> {
        let record_id = value.direct_object_index()?;
        Some(self.object_record_by_id(record_id))
    }

    /// The fixed base of the ordinary-object record range once it has been reserved.
    ///
    /// A native reader may combine this with an ID from a current live, rooted direct-object
    /// Value. It must end before any safepoint and must not retain a record pointer afterward.
    #[inline]
    pub fn object_record_base(&self) -> Option<*const Object> {
        self.object_records.base_ptr()
    }

    /// The object of an object, array or promise record, whose field reads the field cache
    /// answers by shape alone (a promise's internal slots change no object operation). A
    /// function's restricted properties (`AtomClass`) need its kind, so a function record,
    /// like a slot, takes the cell-aware path.
    #[inline]
    pub(crate) fn record_object(&self, reference: HeapReference) -> Option<&Object> {
        match reference {
            HeapReference::ObjectRecord(record_id) => Some(self.object_record_by_id(record_id)),
            HeapReference::ArrayRecord(record_id) => {
                // SAFETY: the tagged Value identifies an initialized live array record.
                Some(unsafe { self.array_records.get_live(record_id) })
            }
            HeapReference::PromiseRecord(record_id) => {
                // SAFETY: the tagged Value identifies an initialized live promise record.
                Some(&unsafe { self.promise_records.get_live(record_id) }.object)
            }
            HeapReference::FunctionRecord(_)
            | HeapReference::IteratorRecord(_)
            | HeapReference::CollectionRecord(_)
            | HeapReference::AwaitRecord(_)
            | HeapReference::StringRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::SymbolRecord(_)
            | HeapReference::WasmGcRecord(_)
            | HeapReference::LegacySlot(_) => None,
        }
    }

    /// The object a record holds for `value` (`record_object`), a direct object's first.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn record_object_value(&self, value: Value) -> Option<&Object> {
        match value.direct_object_index() {
            Some(record_id) => Some(self.object_record_by_id(record_id)),
            None => self.record_object(value.heap_reference()?),
        }
    }

    /// `object`'s prototype where a record holds it (`record_object_value`): read from the
    /// stored link, an object record's without decoding it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn record_prototype(&self, object: &Object) -> Option<&Object> {
        match object.proto_link().object_record_id() {
            Some(record_id) => Some(self.object_record_by_id(record_id)),
            None => self.record_object(object.proto().heap_reference()?),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn object_record_by_id(&self, record_id: u32) -> &Object {
        // SAFETY: direct-object Values name live records, retired after weak pruning.
        unsafe { self.object_records.get_live(record_id) }
    }

}
