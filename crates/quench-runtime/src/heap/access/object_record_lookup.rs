//! Heap access: object record lookup.

use super::*;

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
        let mut seen = HashSet::new();
        loop {
            if current == prototype {
                return true;
            }
            if current.is_null() || current.is_undefined() || !seen.insert(current) {
                return false;
            }
            let Some(object) = self.object(current) else {
                return false;
            };
            current = object.proto();
        }
    }

    #[inline(always)]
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

    #[inline(always)]
    pub fn object_mut(&mut self, value: Value) -> Option<&mut Object> {
        if let Some(record_id) = value.direct_object_index() {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            let object = unsafe {
                self.object_records
                    .get_live_mut(record_id, &self.properties)
            };
            widen_narrow_run(object, &mut self.properties);
            return Some(object);
        }
        if let Some(record_id) = value.direct_array_index() {
            // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
            return Some(unsafe { self.array_records.get_live_mut(record_id, &self.properties) });
        }
        if let Some(record_id) = value.direct_function_index() {
            // SAFETY: direct-function Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.function_records
                        .get_live_mut(record_id, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: direct-promise Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.promise_records
                        .get_live_mut(record_id, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_iterator_index() {
            // SAFETY: direct-iterator Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.iterator_records
                        .get_live_mut(record_id, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_collection_index() {
            // SAFETY: direct-collection Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.collection_records
                        .get_live_mut(record_id, &self.properties)
                }
                .object,
            );
        }
        self.get_mut(value)?.object_mut()
    }

    /// `object_mut` for a store of `stored`: the write barrier applies only when `stored`
    /// is a heap reference.
    #[inline(always)]
    pub fn object_store_mut(&mut self, value: Value, stored: Value) -> Option<&mut Object> {
        if let Some(record_id) = value.direct_object_index() {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            // A narrow run stays: the stores that borrow this way (`property_set`) take a
            // narrow value in place and widen the run for any other.
            return Some(unsafe {
                self.object_records
                    .get_live_mut_storing(record_id, stored, &self.properties)
            });
        }
        if let Some(record_id) = value.direct_array_index() {
            // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
            return Some(unsafe {
                self.array_records
                    .get_live_mut_storing(record_id, stored, &self.properties)
            });
        }
        if let Some(record_id) = value.direct_function_index() {
            // SAFETY: direct-function Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.function_records
                        .get_live_mut_storing(record_id, stored, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_promise_index() {
            // SAFETY: direct-promise Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.promise_records
                        .get_live_mut_storing(record_id, stored, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_iterator_index() {
            // SAFETY: direct-iterator Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.iterator_records
                        .get_live_mut_storing(record_id, stored, &self.properties)
                }
                .object,
            );
        }
        if let Some(record_id) = value.direct_collection_index() {
            // SAFETY: direct-collection Values name live records; `&mut self` is exclusive.
            return Some(
                &mut unsafe {
                    self.collection_records.get_live_mut_storing(
                        record_id,
                        stored,
                        &self.properties,
                    )
                }
                .object,
            );
        }
        self.get_mut_storing(value, stored)?.object_mut()
    }

    /// `object_mut` with the property arena, borrowed apart so a caller can grow an owner's
    /// storage in one lookup. A legacy owner passes the generational write barrier first.
    pub(crate) fn object_and_arena_mut(
        &mut self,
        value: Value,
    ) -> Option<(&mut Object, &mut ValueArena)> {
        let reference = value.heap_reference()?;
        if let HeapReference::LegacySlot(index) = reference {
            self.remember(index as usize);
        }
        let object: &mut Object = match reference {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            HeapReference::ObjectRecord(record_id) => unsafe {
                self.object_records
                    .get_live_mut(record_id, &mut self.properties)
            },
            // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
            HeapReference::ArrayRecord(record_id) => unsafe {
                self.array_records
                    .get_live_mut(record_id, &mut self.properties)
            },
            // SAFETY: direct-function Values name live records; `&mut self` is exclusive.
            HeapReference::FunctionRecord(record_id) => {
                &mut unsafe {
                    self.function_records
                        .get_live_mut(record_id, &mut self.properties)
                }
                .object
            }
            // SAFETY: direct-promise Values name live records; `&mut self` is exclusive.
            HeapReference::PromiseRecord(record_id) => {
                &mut unsafe {
                    self.promise_records
                        .get_live_mut(record_id, &mut self.properties)
                }
                .object
            }
            // SAFETY: direct-iterator Values name live records; `&mut self` is exclusive.
            HeapReference::IteratorRecord(record_id) => {
                &mut unsafe {
                    self.iterator_records
                        .get_live_mut(record_id, &mut self.properties)
                }
                .object
            }
            // SAFETY: direct-collection Values name live records; `&mut self` is exclusive.
            HeapReference::CollectionRecord(record_id) => {
                &mut unsafe {
                    self.collection_records
                        .get_live_mut(record_id, &mut self.properties)
                }
                .object
            }
            HeapReference::AwaitRecord(_)
            | HeapReference::StringRecord(_)
            | HeapReference::V128Record(_)
            | HeapReference::EnvironmentRecord(_)
            | HeapReference::SymbolRecord(_)
            | HeapReference::WasmGcRecord(_) => {
                return None;
            }
            HeapReference::LegacySlot(index) => self
                .slots
                .get_mut(index as usize)?
                .cell
                .as_mut()?
                .object_mut()?,
        };
        Some((object, &mut self.properties))
    }

    #[quench_macros::test_visible]
    /// Changes a published object's shape, retiring target-shape readers first.
    pub(crate) fn set_object_shape(&mut self, value: Value, shape: u32) {
        let (object, arena) = self
            .object_and_arena_mut(value)
            .expect("shape owner is an object");
        object.set_shape(shape, arena);
    }

    /// A detached object may be a clone of a published one; notify conservatively.
    pub(crate) fn set_detached_object_shape(&mut self, object: &mut Object, shape: u32) {
        object.set_shape(shape, &mut self.properties);
    }

    /// The Map and Set record reservation's base (`NATIVE_COLLECTION_LAYOUT`), where reserved.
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
    #[inline(always)]
    pub fn record_object_value(&self, value: Value) -> Option<&Object> {
        match value.direct_object_index() {
            Some(record_id) => Some(self.object_record_by_id(record_id)),
            None => self.record_object(value.heap_reference()?),
        }
    }

    /// `object`'s prototype where a record holds it (`record_object_value`): read from the
    /// stored link, an object record's without decoding it.
    #[inline(always)]
    pub(crate) fn record_prototype(&self, object: &Object) -> Option<&Object> {
        match object.proto_link().object_record_id() {
            Some(record_id) => Some(self.object_record_by_id(record_id)),
            None => self.record_object(object.proto().heap_reference()?),
        }
    }

    #[inline(always)]
    pub fn object_record_by_id(&self, record_id: u32) -> &Object {
        // SAFETY: direct-object Values name live records, retired after weak pruning.
        unsafe { self.object_records.get_live(record_id) }
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn object_record_mut(&mut self, value: Value) -> Option<&mut Object> {
        let record_id = value.direct_object_index()?;
        // SAFETY: direct-object Values name live records and `&mut self` is exclusive.
        Some(unsafe {
            self.object_records
                .get_live_mut(record_id, &self.properties)
        })
    }
}
