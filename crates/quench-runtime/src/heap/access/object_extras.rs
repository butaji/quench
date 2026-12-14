//! Object extras reached through the heap: an object's `ExtrasRecord` and its `RareExtras`, read
//! and changed with the extras arena beside the object records. The `Object` methods take the
//! arena; these name the object by its value, so a caller never borrows the arena itself.

use super::super::element_arena::ElementArena;
use super::super::extras_arena::{ExtrasArena, ExtrasRecord};
use super::super::{
    DescriptorHooks, ElementFacts, Heap, NormalizedKey, Object, ObjectBrand, RareExtras,
    StackData, StructuredSerialization,
};
use super::widen_narrow_run;
use crate::bitset::BitSet;
use crate::bytecode::Atom;
use crate::host::ModuleSource;
use crate::value::Value;
use crate::vm::program_store::ProgramId;

impl Heap {
    /// The extras record of the object `value`, where it has one.
    pub(crate) fn object_extras(&self, value: Value) -> Option<&ExtrasRecord> {
        self.object(value)?.extras(&self.extras_arena)
    }

    /// The extras arena, for an object that is not yet in the heap (its extras are taken here).
    pub(crate) fn extras_arena_mut(&mut self) -> &mut ExtrasArena {
        &mut self.extras_arena
    }

    /// The extras arena's record base (`staged::Table::ExtrasRecords`).
    pub fn extras_record_base(&self) -> *const ExtrasRecord {
        self.extras_arena.records_base()
    }

    /// The rare extras of the object `value`, where it has any.
    pub(crate) fn object_rare(&self, value: Value) -> Option<&RareExtras> {
        self.object(value)?.rare(&self.extras_arena)
    }

    /// The rare extras of the object `value` for a change, made empty on first use.
    pub(crate) fn object_rare_mut(&mut self, value: Value) -> Option<&mut RareExtras> {
        let (object, extras, elements) = self.object_and_extras_mut(value)?;
        Some(object.rare_mut(extras, elements))
    }

    /// The object `value` with the extras and element arenas, borrowed apart for a change. Direct
    /// objects and arrays only: the other families' objects keep their extras through their own
    /// records.
    fn object_and_extras_mut(
        &mut self,
        value: Value,
    ) -> Option<(&mut Object, &mut ExtrasArena, &mut ElementArena)> {
        let object: &mut Object = if let Some(record_id) = value.direct_object_index() {
            // SAFETY: a direct-object Value names a live record; `&mut self` is exclusive.
            let object = unsafe { self.object_records.get_live_mut(record_id) };
            widen_narrow_run(
                object,
                &mut self.properties,
                &mut self.extras_arena,
                &mut self.element_arena,
            );
            object
        } else {
            let record_id = value.direct_array_index()?;
            // SAFETY: a direct-array Value names a live array record; the array's object is its
            // first field.
            unsafe { self.array_records.get_live_mut(record_id) }
        };
        Some((object, &mut self.extras_arena, &mut self.element_arena))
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

    /// Whether the object `value` may never be transferred (`forbid_object_structured_transfer`).
    pub(crate) fn object_structured_transfer_forbidden(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.is_structured_transfer_forbidden(&self.extras_arena))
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

    /// The first live value-keyed property of the object `value`, as (key, value).
    pub(crate) fn object_value_key_first(&self, value: Value) -> Option<(Value, Value)> {
        self.object(value)?.value_key_first(&self.extras_arena)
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

    /// The arguments mapping of an arguments object (`Object::arguments_map`).
    pub(crate) fn object_arguments_map(&self, value: Value) -> Option<&BitSet> {
        self.object(value)?.arguments_map(&self.extras_arena)
    }

    /// The lane activation depth of an arguments object's window (`Object::window_depth`).
    pub(crate) fn object_window_depth(&self, value: Value) -> Option<usize> {
        self.object(value)?.window_depth(&self.extras_arena)
    }

    /// What has been recorded about the object's properties (`Object::element_facts`).
    pub(crate) fn object_element_facts(&self, value: Value) -> ElementFacts {
        self.object(value)
            .map_or(ElementFacts(0), |object| object.element_facts(&self.extras_arena))
    }

    /// The external address of a host object (`Object::external_address`).
    pub(crate) fn object_external_address(&self, value: Value) -> Option<usize> {
        self.object(value)?.external_address(&self.extras_arena)
    }

    /// The hooks a metatable's first attachment derived (`Object::descriptor_hooks`).
    pub(crate) fn object_descriptor_hooks(&self, value: Value) -> Option<DescriptorHooks> {
        self.object(value)?.descriptor_hooks(&self.extras_arena)
    }

    /// The creation realm of a function that is not in the main realm.
    pub(crate) fn object_function_realm_override(&self, value: Value) -> Option<Value> {
        self.object(value)?.function_realm_override(&self.extras_arena)
    }

    /// Whether the prototype `value` has its lookup state ready (`Object::prototype_lookup_ready`).
    pub(crate) fn object_prototype_lookup_ready(&self, value: Value) -> bool {
        self.object(value)
            .is_some_and(|object| object.prototype_lookup_ready(&self.extras_arena))
    }

    /// The brand of the object `value`, which is `Ordinary` where it has no extras.
    pub(crate) fn object_brand(&self, value: Value) -> ObjectBrand {
        self.object(value)
            .map_or(ObjectBrand::Ordinary, |object| object.brand(&self.extras_arena))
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

    /// Sets the primitive an object wraps (`Object::set_boxed_primitive`).
    pub(crate) fn set_object_boxed_primitive(&mut self, value: Value, primitive: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_boxed_primitive(extras, elements, primitive))
    }

    /// Sets a function's creation realm (`Object::set_function_realm_override`).
    pub(crate) fn set_object_function_realm_override(&mut self, value: Value, realm: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.set_function_realm_override(extras, elements, realm)
        })
    }

    /// Sets the stack data of an error object (`Object::set_stack_data`).
    pub(crate) fn set_object_stack_data(&mut self, value: Value, data: StackData) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_stack_data(extras, elements, data))
    }

    /// Sets how structured serialization treats the object `value`.
    pub(crate) fn set_object_structured_serialization(
        &mut self,
        value: Value,
        policy: StructuredSerialization,
    ) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.set_structured_serialization(extras, elements, policy)
        })
    }

    /// Forbids structured transfer of the object `value` (`Object::forbid_structured_transfer`).
    pub(crate) fn forbid_object_structured_transfer(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.forbid_structured_transfer(extras, elements)
        })
    }

    /// Sets a metatable's hooks (`Object::set_descriptor_hooks`).
    pub(crate) fn set_object_descriptor_hooks(&mut self, value: Value, hooks: DescriptorHooks) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_descriptor_hooks(extras, elements, hooks))
    }

    /// Drops a metatable's hooks, as a write of one of them does (`Object::drop_descriptor_hooks`).
    pub(crate) fn drop_object_descriptor_hooks(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, _elements| object.drop_descriptor_hooks(extras))
    }

    /// Sets the bindings of a module namespace object (`Object::set_module_bindings`).
    pub(crate) fn set_object_module_bindings(
        &mut self,
        value: Value,
        bindings: Vec<(Atom, ProgramId, u16)>,
    ) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.set_module_bindings(extras, elements, bindings)
        })
    }

    /// Sets or clears the deferred module of the object `value` (`Object::set_deferred_module`).
    pub(crate) fn set_object_deferred_module(&mut self, value: Value, module: Option<ModuleSource>) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.set_deferred_module(extras, elements, module)
        })
    }

    /// Makes the object `value` a module namespace (`Object::set_module_namespace`).
    pub(crate) fn set_object_module_namespace(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_module_namespace(extras, elements))
    }

    /// Maps the first `count` arguments of the object `value` (`Object::set_arguments_map`).
    pub(crate) fn set_object_arguments_map(&mut self, value: Value, count: usize) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_arguments_map(extras, elements, count))
    }

    /// Makes the object `value` an arguments object (`Object::set_arguments_object`).
    pub(crate) fn set_object_arguments_object(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_arguments_object(extras, elements))
    }

    /// Records the lane activation depth of an arguments object's window (`Object::set_window_depth`).
    pub(crate) fn set_object_window_depth(&mut self, value: Value, depth: usize) -> Option<()> {
        self.with_object_extras(value, |object, extras, _elements| object.set_window_depth(extras, depth))
    }

    /// Sets the external address of a host object (`Object::set_external_address`).
    pub(crate) fn set_object_external_address(&mut self, value: Value, address: usize) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.set_external_address(extras, elements, address)
        })
    }

    /// Marks the object `value` as raw JSON (`Object::set_raw_json`).
    pub(crate) fn set_object_raw_json(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.set_raw_json(extras, elements))
    }

    /// Sets the value-keyed property `norm` of the object `value` (`Object::value_key_set`).
    pub(crate) fn set_object_value_key(
        &mut self,
        value: Value,
        norm: NormalizedKey,
        key: Value,
        stored: Value,
    ) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| {
            object.value_key_set(extras, elements, norm, key, stored)
        })
    }

    /// Marks the object `value` as used as a prototype (`Object::mark_as_prototype`).
    pub(crate) fn mark_object_as_prototype(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.mark_as_prototype(extras, elements))
    }

    /// Prepares the lookup state of the prototype `value` (`Object::prepare_prototype_lookup`).
    pub(crate) fn prepare_object_prototype_lookup(&mut self, value: Value) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.prepare_prototype_lookup(extras, elements))
    }

    /// Records one element fact of the object `value` (`Object::mark_element_fact`).
    pub(crate) fn mark_object_element_fact(&mut self, value: Value, bit: u8) -> Option<()> {
        self.with_object_extras(value, |object, extras, elements| object.mark_element_fact(extras, elements, bit))
    }
}
