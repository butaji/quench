//! Object extras reached through the heap: an object's `ExtrasRecord` and its `RareExtras`, read
//! and changed with the extras arena beside the object records. The `Object` methods take the
//! arena; these name the object by its value, so a caller never borrows the arena itself.

use super::super::element_arena::ElementArena;
use super::super::extras_arena::{ExtrasArena, ExtrasRecord};
use super::super::{
    DescriptorHooks, Heap, NormalizedKey, Object, StackData, StructuredSerialization,
};
use super::widen_narrow_run;
use crate::bytecode::Atom;
use crate::host::ModuleSource;
use crate::value::Value;
use crate::vm::program_store::ProgramId;

impl Heap {

    /// The extras arena the objects' extras records live in.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn extras_arena(&self) -> &ExtrasArena {
        &self.extras_arena
    }

    /// Both arenas a header or record is built in, for one write to each.
    pub(crate) fn arenas_mut(&mut self) -> (&mut ExtrasArena, &mut ElementArena) {
        (&mut self.extras_arena, &mut self.element_arena)
    }

    /// The extras arena's record base (`staged::Table::ExtrasRecords`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn extras_record_base(&self) -> *const ExtrasRecord {
        self.extras_arena.records_base()
    }

    /// Runs `change` on the object `value` and the extras and element arenas, after its narrow
    /// run widens (an extras record takes a wide run's start only). `None` for a value that is
    /// no object.
    fn with_object_extras<R>(
        &mut self,
        value: Value,
        change: impl FnOnce(&mut Object, &mut ExtrasArena, &mut ElementArena) -> R,
    ) -> Option<R> {
        let (object, properties, extras, elements) = self.object_arenas_mut(value)?;
        widen_narrow_run(object, properties, extras, elements);
        Some(change(object, extras, elements))
    }

    // Readers. A value that is no object reads as the field's default.

    /// The primitive an object wraps (`Object::boxed_primitive`).
    pub(crate) fn object_boxed_primitive(&self, value: Value) -> Option<Value> {
        self.object(value)?.boxed_primitive(&self.extras_arena)
    }

    /// The stack data of an error object (`Object::stack_data`).
    pub(crate) fn object_stack_data(&self, value: Value) -> Option<&StackData> {
        self.object(value)?.stack_data(&self.extras_arena)
    }

    /// How structured serialization treats the object `value`.
    pub(crate) fn object_structured_serialization(&self, value: Value) -> StructuredSerialization {
        self.object(value).map_or(StructuredSerialization::Ordinary, |object| {
            object.structured_serialization(&self.extras_arena)
        })
    }

    /// The module source a deferred module object holds until it is evaluated.
    pub(crate) fn object_deferred_module(&self, value: Value) -> Option<&ModuleSource> {
        self.object(value)?.deferred_module(&self.extras_arena)
    }

    /// The bindings of a module namespace object, `(name, program, slot)` each.
    pub(crate) fn object_module_bindings(&self, value: Value) -> &[(Atom, ProgramId, u16)] {
        self.object(value)
            .map_or(&[][..], |object| object.module_bindings(&self.extras_arena))
    }

    /// Whether the object `value` was used as a prototype (`Object::was_used_as_prototype`).
    pub fn object_was_used_as_prototype(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.was_used_as_prototype(&self.extras_arena))
    }

    /// Whether the object `value` holds value-keyed properties.
    pub(crate) fn object_has_value_keys(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.has_value_keys(&self.extras_arena))
    }

    /// The value-keyed property `norm` of the object `value`.
    pub(crate) fn object_value_key_get(&self, value: Value, norm: NormalizedKey) -> Option<Value> {
        self.object(value)?.value_key_get(&self.extras_arena, norm)
    }

    /// Counts live `1..=max_key` integer keys from `value`'s `ValueKeyMap` into `buckets`.
    pub(crate) fn object_value_key_buckets(
        &self,
        value: Value,
        max_key: usize,
        buckets: &mut [usize],
    ) {
        if let Some(object) = self.object(value) {
            object.count_value_key_buckets(&self.extras_arena, max_key, buckets);
        }
    }

    /// Promotes `1..=new_len` integer keys from `value`'s `ValueKeyMap` into dense 1-based storage.
    pub(crate) fn promote_one_based_from_map(&mut self, value: Value, new_len: usize) {
        if let Some(mut edge) = self.object_mutation(value) {
            let grown = edge.rehash_positive_ints_up_to(new_len);
            self.charge_grown_elements(grown);
        }
    }

    /// The value-keyed property after `norm` of the object `value`. `None` where the object has
    /// no value-keyed table at all (`value_key_next` answers `Err`).
    pub(crate) fn object_value_key_next(
        &self,
        value: Value,
        norm: NormalizedKey,
    ) -> Option<Result<Option<(Value, Value)>, ()>> {
        Some(self.object(value)?.value_key_next(&self.extras_arena, norm))
    }

    /// The lane activation depth of an arguments object's window (`Object::window_depth`).
    pub(crate) fn object_window_depth(&self, value: Value) -> Option<usize> {
        self.object(value)?.window_depth(&self.extras_arena)
    }

    /// The external address of a host object (`Object::external_address`).
    pub(crate) fn object_external_address(&self, value: Value) -> Option<usize> {
        self.object(value)?.external_address(&self.extras_arena)
    }

    /// Whether the prototype `value` has its lookup state ready (`Object::prototype_lookup_ready`).
    pub(crate) fn object_prototype_lookup_ready(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.prototype_lookup_ready(&self.extras_arena))
    }

    /// Whether the object `value` is an arguments object (`Object::is_arguments_object`); false for a value that is no object.
    pub fn object_is_arguments(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.is_arguments_object(&self.extras_arena))
    }

    /// Whether the object `value` is a module namespace (`Object::is_module_namespace`); false for a value that is no object.
    pub fn object_is_module_namespace(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.is_module_namespace(&self.extras_arena))
    }

    /// Whether the object `value` is extensible (`Object::is_extensible`); false for a value that is no object.
    pub fn object_is_extensible(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.is_extensible(&self.extras_arena))
    }

    /// A copy of the object `value` that a reader may hold while the heap changes: the object's
    /// `duplicate`, which `release_object_copy` frees. `None` for a value that is no object.
    pub(crate) fn object_copy(&mut self, value: Value) -> Option<Object> {
        let (payload, layout) = self.object(value)?.stored_words();
        let alias = Object::from_stored_words(payload, layout);
        Some(alias.duplicate(&mut self.extras_arena))
    }

    /// Releases a copy from `object_copy`: its own extras record and rare slot. The copy does not
    /// own the values or elements it shares with the object.
    pub(crate) fn release_object_copy(&mut self, copy: &Object) {
        if let Some(id) = copy.extras_id() {
            self.extras_arena.release(id);
        }
    }

    /// The subject of the watched object `value` (`Object::watched_subject`).
    pub fn object_watched_subject(&self, value: Value) -> Option<u32> {
        self.object(value)?.watched_subject(&self.extras_arena)
    }

    // Writers. Each returns `None` for a value that is no object.

    /// Sets the stack data of an error object (`Object::set_stack_data`).
    pub(crate) fn set_object_stack_data(&mut self, value: Value, data: StackData) -> Option<()> {
        let mut edge = self.object_mutation(value)?;
        edge.set_stack_data(data);
        Some(())
    }

    /// Sets a metatable's hooks (`Object::set_descriptor_hooks`).
    pub(crate) fn set_object_descriptor_hooks(&mut self, value: Value, hooks: DescriptorHooks) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_descriptor_hooks(extras, elements, hooks))
    }

    /// Drops a metatable's hooks, as a write of one of them does (`Object::drop_descriptor_hooks`).
    pub(crate) fn drop_object_descriptor_hooks(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, _elements| object.drop_descriptor_hooks(extras))
    }

    /// Prepares the lookup state of the prototype `value` (`Object::prepare_prototype_lookup`).
    pub(crate) fn prepare_object_prototype_lookup(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.prepare_prototype_lookup(extras, elements))
    }

}
