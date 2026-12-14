use super::promise::ThenCapability;
use super::*;
use crate::api::DescriptorFields;
use crate::heap::{ArrayFromAsyncAwait, ArrayFromAsyncState};

mod array_from;
mod array_from_async;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArrayFromTarget {
    Array,
    TypedArray,
}

#[path = "array_default_sort.rs"]
mod default_sort;

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn array_modern_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayToReversed | Native::ArrayToSpliced => {
                self.array_copy_native(p, native, this, args)
            }
            Native::ArraySort => self.array_sort_native(p, this, args, true),
            Native::ArrayToSorted => self.array_sort_native(p, this, args, false),
            Native::ArraySpecies => Ok(this),
            Native::ArrayToString => self.array_to_string_native(p, this),
            Native::ArrayToLocaleString => self.array_to_locale_string_native(p, this, args),
            _ => self.array_construction_native(p, native, this, args),
        }
    }

    /// The modern natives that build an array or typed array from their arguments.
    fn array_construction_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::ArrayFrom => self.array_from_native(p, this, args, ArrayFromTarget::Array),
            Native::TypedArrayFrom => {
                self.array_from_native(p, this, args, ArrayFromTarget::TypedArray)
            }
            Native::ArrayFromAsync => self.array_from_async_native(p, this, args),
            Native::ArrayOf => self.array_of_native(p, this, args),
            Native::TypedArrayOf => self.typed_array_of_native(p, this, args),
            _ => unreachable!("non-modern native routed to modern array dispatch"),
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn array_values(&self, this: Value) -> Result<Vec<Value>, JsError> {
        Ok(self.array_value_list(this)?.collect())
    }

    /// The values of array `this` in index order, read as the caller consumes them, so a list
    /// can be filled without an intermediate `Vec` (`array_values` collects it).
    pub(super) fn array_value_list(
        &self,
        this: Value,
    ) -> Result<impl Iterator<Item = Value> + '_, JsError> {
        let Some(elements) = self.heap.array_elements(this) else {
            return Err(JsError("modern array method receiver is not array".into()));
        };
        let length = self.heap.sparse_length(this).unwrap_or(elements.len(self.heap.element_arena()));
        Ok((0..length).map(move |index| self.array_value_at(this, index)))
    }

    pub fn new_array(&mut self, values: Vec<Value>) -> Value {
        self.new_array_with_prototype(values, self.array_prototype_for_realm(self.realm.globals))
    }

    /// `store_fresh_array_element` of a map's result (`fresh_array_iteration`), which
    /// `hole_array` made with the receiver's length, below that length: the value written into
    /// the array record's own wide backing in place where the write barrier logs nothing
    /// (`record_array_store_mut_unlogged`), with no barrier call, copy or growth. Any other
    /// store (a slot array, a logging store, a backing a collection encoded) takes
    /// `store_fresh_array_element`, which ends the same.
    #[inline(always)]
    pub(super) fn store_fresh_map_element(&mut self, array: Value, index: usize, value: Value) {
        if let Some(object) = self.heap.record_array_store_mut_unlogged(array, value)
            && let Some(elements) = object.elements_mut(self.heap.extras_arena(), self.heap.element_arena(), self.heap.extras_arena(), self.heap.element_arena()).unique_mut()
            && index < elements.len()
        {
            elements.set(self.heap.element_arena(), index, value);
            return;
        }
        self.store_fresh_array_element(array, index, value);
    }

    pub(super) fn new_array_with_prototype(
        &mut self,
        values: Vec<Value>,
        prototype: Value,
    ) -> Value {
        self.heap.alloc_new_array(
            Self::empty_object(prototype),
            values,
        )
    }

    fn array_to_string_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let join = self.intern_atom("join");
        let method = self.get_property(p, this, join)?;
        if self.is_function(method) {
            self.call_value(p, method, this, &[])
        } else {
            self.object_prototype_to_string(p, this)
        }
    }

    pub(super) fn array_to_locale_string_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        self.array_to_locale_string_with_length(p, object, length, args)
    }

    pub(super) fn array_to_locale_string_with_length(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        length: usize,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let to_locale_string = self.intern_atom("toLocaleString");
        let invoke_arguments = [
            args.first().copied().unwrap_or(Value::UNDEFINED),
            args.get(1).copied().unwrap_or(Value::UNDEFINED),
        ];
        let separator = JsString::from_text(",");
        let mut result = super::wtf16::JsStringBuilder::default();
        for index in 0..length {
            if index != 0 {
                result.append(&separator);
            }
            let value = self.get_index(p, object, Value::number(index as f64))?;
            if value.is_null() || value.is_undefined() {
                continue;
            }
            let method = self.get_property(p, value, to_locale_string)?;
            if !self.is_function(method) {
                return Err(self.type_error(p, "toLocaleString is not callable".into()));
            }
            let element = self.call_value(p, method, value, &invoke_arguments)?;
            // The element's units are appended as they are, so a lone surrogate survives.
            result.append(&self.coerce_js_string(p, element)?);
        }
        let output = self.string_build_result(p, result.finish())?;
        Ok(self.heap.alloc_string(output))
    }

    pub(super) fn array_create(
        &mut self,
        p: &ResidualProgram,
        length: usize,
    ) -> Result<Value, JsError> {
        if length > MAX_ARRAY_LENGTH {
            return Err(self.range_error(p, "invalid array length".into()));
        }
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        let array = self.heap.alloc_new_array(
            Self::empty_object(prototype),
            Vec::new(),
        );
        self.heap.sparse_set_length(array, length);
        Ok(array)
    }

    pub(super) fn create_data_property_or_throw(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        index: usize,
        value: Value,
    ) -> Result<(), JsError> {
        if self.create_plain_array_element(target, index, value) {
            return Ok(());
        }
        let key = self.to_property_key(p, Value::number(index as f64))?;
        let record = DescriptorFields::<Value>::data(value);
        if self.define_own_property_record(p, target, key, record)? {
            Ok(())
        } else {
            Err(self.type_error(p, "cannot create data property".into()))
        }
    }

    /// CreateDataProperty on an extensible ordinary array whose elements and `length` carry
    /// only default attributes: every element is a writable, enumerable, configurable data
    /// property, so the definition always succeeds and is the element store itself. Other
    /// receivers take the full DefineOwnProperty path.
    fn create_plain_array_element(&mut self, target: Value, index: usize, value: Value) -> bool {
        let Some(object) = self.heap.array(target) else {
            return false;
        };
        // An array's `length` keeps non-default attributes only as a recorded descriptor.
        let length_descriptor = object.has_length_descriptor(self.heap.extras_arena());
        let plain = index < MAX_ARRAY_LENGTH
            && object.is_extensible(self.heap.extras_arena())
            && !object.has_indexed_descriptors(self.heap.extras_arena())
            && !object.is_arguments_object(self.heap.extras_arena())
            && (!length_descriptor
                || self
                    .descriptors
                    .get(&(target, PropertyKey::string(self.atom.length)))
                    .is_none_or(|length| length.writable));
        plain && self.set_array_element(target, index, value)
    }

    pub fn iterator_abrupt(
        &mut self,
        p: &ResidualProgram,
        iterator: Value,
        mut error: JsError,
    ) -> JsError {
        let thrown = error.thrown_value().map(|value| self.heap.root(value));
        let _ = self.iterator_close(p, iterator);
        if let Some(root) = thrown {
            error.replace_thrown_value(self.heap.root_value(root).unwrap());
            self.heap.release_root(root);
        }
        error
    }

    fn array_sort_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        mutate: bool,
    ) -> Result<Value, JsError> {
        let comparator = args.first().copied().filter(|value| !value.is_undefined());
        if let Some(value) = comparator
            && !self.is_function(value)
        {
            return Err(self.type_error(p, "sort comparator is not callable".into()));
        }
        let object = self.box_object_or_type_error(p, this)?;
        // The receiver, the comparator and every value read stay reachable while guest code
        // (getters, the comparator) runs: they join the call roots for the whole sort.
        self.with_call_roots([object].into_iter().chain(comparator), |vm| {
            vm.array_sort_rooted(p, object, comparator, mutate)
        })
    }

    /// `array_sort_native` once its receiver and comparator are rooted.
    fn array_sort_rooted(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        comparator: Option<Value>,
        mutate: bool,
    ) -> Result<Value, JsError> {
        let length = self.array_like_length(p, object)?;
        if !mutate && length > MAX_ARRAY_LENGTH {
            return Err(self.range_error(p, "invalid array length".into()));
        }
        let roots = self.active.call_roots.len();
        let (mut values, undefined_count) = match self.dense_sort_values(object, length) {
            Some((values, undefined_count)) => {
                self.active.call_roots.extend_from_slice(&values);
                (values, undefined_count)
            }
            None => self.read_sort_values(p, object, length, mutate)?,
        };
        let sorted = match comparator {
            Some(comparator) => {
                self.with_prepared_callback(comparator, Value::UNDEFINED, |vm, prepared| {
                    super::sort::try_stable_sort_by(&mut values, |left, right| {
                        vm.compare_sort_callback(p, prepared, *left, *right)
                    })
                })
            }
            None => self.sort_by_string_order(p, &mut values),
        };
        let outcome = sorted
            .and_then(|()| self.store_sorted(p, object, &values, undefined_count, length, mutate));
        self.active.call_roots.truncate(roots);
        outcome
    }

    /// The sorted `values`, then `undefined_count` undefineds and holes up to `length`:
    /// written back into `object` when sorting in place, else a new array.
    fn store_sorted(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        values: &[Value],
        undefined_count: usize,
        length: usize,
        mutate: bool,
    ) -> Result<Value, JsError> {
        if !mutate {
            let mut result = values.to_vec();
            result.resize(length, Value::UNDEFINED);
            return Ok(self.new_array(result));
        }
        let sorted_count = values.len();
        // Each Set of a dense array's present element writes an own writable data element.
        if sorted_count == length && self.can_copy_back(object, length) {
            let Some(array) = self.heap.array_mut(object) else {
                unreachable!("matched an array above");
            };
            super::index::mutable_array_elements(array.elements_mut(self.heap.extras_arena(), self.heap.element_arena(), self.heap.extras_arena(), self.heap.element_arena())).copy_from(self.heap.element_arena(), 0, values);
            return Ok(object);
        }
        self.write_sorted_elements(p, object, values, sorted_count, undefined_count, length)?;
        Ok(object)
    }

    /// The element-wise write-back of a sort in place: `values`, then `undefined_count`
    /// undefineds, then the holes up to `length`, which are deleted.
    fn write_sorted_elements(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        values: &[Value],
        sorted_count: usize,
        undefined_count: usize,
        length: usize,
    ) -> Result<(), JsError> {
        for (index, value) in values.iter().enumerate() {
            self.set_index_mode(p, object, Value::number(index as f64), *value, true)?;
        }
        for index in sorted_count..sorted_count + undefined_count {
            self.set_index_mode(
                p,
                object,
                Value::number(index as f64),
                Value::UNDEFINED,
                true,
            )?;
        }
        for index in sorted_count + undefined_count..length {
            let deleted = self.object_delete_property(p, &[object, Value::number(index as f64)])?;
            if !self.truthy(deleted) {
                return Err(self.type_error(p, "cannot delete array-like element".into()));
            }
        }
        Ok(())
    }
}
