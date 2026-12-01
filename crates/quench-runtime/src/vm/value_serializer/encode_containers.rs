//! value serializer: encode containers.

use super::*;

mod buffers;

/// The receiver kinds `wire_other_receiver` dispatches on, past arrays and ordinary objects.
enum ReceiverKind {
    Date(f64),
    RegExp(JsString, String),
    Map(Vec<Value>),
    Set(Vec<Value>),
    ArrayBuffer,
    View,
    Other,
}

/// `WriteJSRegExp`: the source, then the flags as bits.
fn put_regexp(output: &WireOutput, source: &JsString, flags: &str) {
    let bits = flags
        .chars()
        .filter_map(|flag| REGEXP_FLAG_BITS.iter().find(|(name, _)| *name == flag))
        .fold(0u32, |bits, (_, bit)| bits | (1 << bit));
    put_tag(output, tag::REGEXP);
    put_string(output, source.units());
    put_varint(output, u64::from(bits));
}

impl Vm {
    /// `WriteJSReceiver`: a reference to an earlier object, or a newly numbered one.
    pub(super) fn wire_receiver<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        if let Some(id) = serializer.ids.get(&value) {
            put_tag(&output, tag::OBJECT_REFERENCE);
            put_varint(&output, u64::from(*id));
            return Ok(());
        }
        let id = serializer.ids.len() as u32;
        serializer.ids.insert(value, id);
        serializer.roots.push(self.heap.root(value));
        if self.is_function(value) || matches!(self.heap.get(value), Some(Cell::Proxy { .. })) {
            return Err(self.uncloneable_with(program, hooks, value));
        }
        let _stack = self.enter_stack()?;
        if self
            .object_data(value)
            .is_some_and(Object::is_arguments_object)
        {
            return Err(self.uncloneable_with(program, hooks, value));
        }
        self.wire_numbered_receiver(program, serializer, hooks, value, &output)
    }

    /// `WriteJSReceiver` once the receiver has its id: host objects, errors, wrappers,
    /// ordinary objects, arrays, then the other kinds.
    fn wire_numbered_receiver<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
        output: &WireOutput,
    ) -> Result<(), JsError> {
        if let Some(object) = self.heap.object_record(value) {
            if object.structured_serialization() != crate::heap::StructuredSerialization::Ordinary {
                return self.wire_host_object(program, serializer, hooks, value);
            }
            if object.has_error_data() {
                return self.wire_error(program, serializer, hooks, value);
            }
            if object.is_module_namespace() || self.is_promise(value) {
                return Err(self.uncloneable_with(program, hooks, value));
            }
            if let Some((_, inner)) = self.boxed_primitive_data(value) {
                return self.wire_primitive_wrapper(program, output, hooks, value, inner);
            }
            return self.wire_plain_object(program, serializer, hooks, value, output);
        }
        if self.heap.array(value).is_some() {
            return self.wire_array(program, serializer, hooks, value);
        }
        self.wire_other_receiver(program, serializer, hooks, value, output)
    }

    /// `WriteJSObject` of an ordinary object: its enumerable keys, then their values.
    fn wire_plain_object<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
        output: &WireOutput,
    ) -> Result<(), JsError> {
        put_tag(output, tag::BEGIN_JS_OBJECT);
        let keys = self.wire_enumerable_keys(program, value, false)?;
        let written = self.wire_properties(program, serializer, hooks, value, &keys)?;
        put_tag(output, tag::END_JS_OBJECT);
        put_varint(output, u64::from(written));
        Ok(())
    }

    /// The receiver kinds past arrays and ordinary objects: dates, regular expressions,
    /// collections, buffers and views.
    fn wire_other_receiver<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
        output: &WireOutput,
    ) -> Result<(), JsError> {
        match self.receiver_kind(value) {
            ReceiverKind::Date(milliseconds) => {
                put_tag(output, tag::DATE);
                put_double(output, milliseconds);
                Ok(())
            }
            ReceiverKind::RegExp(source, flags) => {
                put_regexp(output, &source, &flags);
                Ok(())
            }
            ReceiverKind::Map(entries) | ReceiverKind::Set(entries) => {
                self.wire_collection(program, serializer, hooks, value, output, entries)
            }
            ReceiverKind::ArrayBuffer => self.wire_array_buffer(program, serializer, hooks, value),
            ReceiverKind::View if serializer.views_as_host_objects => {
                self.wire_host_object(program, serializer, hooks, value)
            }
            ReceiverKind::View => self.wire_view(program, output, hooks, value),
            ReceiverKind::Other => Err(self.uncloneable_with(program, hooks, value)),
        }
    }

    /// The kind of a receiver that is neither an array nor an ordinary object.
    fn receiver_kind(&self, value: Value) -> ReceiverKind {
        match self.heap.get(value) {
            Some(Cell::Date { milliseconds, .. }) => ReceiverKind::Date(*milliseconds),
            Some(Cell::RegExp { meta, .. }) => {
                ReceiverKind::RegExp(meta.source.clone(), meta.flags.text())
            }
            // Copy the entries first: serializing them can run guest code.
            _ if let Some(entries) = self.heap.map_entries(value) => ReceiverKind::Map(
                entries
                    .iter()
                    .flat_map(|(key, value)| [key, value])
                    .collect(),
            ),
            _ if let Some(entries) = self.heap.set_entries(value) => {
                ReceiverKind::Set(entries.iter().collect())
            }
            Some(Cell::ArrayBuffer { .. }) => ReceiverKind::ArrayBuffer,
            Some(Cell::TypedArray { .. } | Cell::DataView { .. }) => ReceiverKind::View,
            _ => ReceiverKind::Other,
        }
    }

    /// `WriteJSMap` or `WriteJSSet`: the entries, rooted while they are written.
    fn wire_collection<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
        output: &WireOutput,
        entries: Vec<Value>,
    ) -> Result<(), JsError> {
        let map = self.heap.is_map(value);
        let roots: Vec<RootId> = entries
            .into_iter()
            .map(|entry| self.heap.root(entry))
            .collect();
        put_tag(
            output,
            if map {
                tag::BEGIN_JS_MAP
            } else {
                tag::BEGIN_JS_SET
            },
        );
        let written = self.wire_rooted_sequence(program, serializer, hooks, &roots);
        put_tag(
            output,
            if map {
                tag::END_JS_MAP
            } else {
                tag::END_JS_SET
            },
        );
        put_varint(output, roots.len() as u64);
        written
    }

    /// `WriteHostObject`: the tag, then the embedder's contents.
    pub(super) fn wire_host_object<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        object: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        put_tag(&output, tag::HOST_OBJECT);
        match hooks.write_host_object(self, program, &output, object)? {
            Some(next) => {
                let root = self.heap.root(next);
                let written = self.wire_write(program, serializer, hooks, next);
                self.heap.release_root(root);
                written
            }
            None => Ok(()),
        }
    }

    /// Write rooted values in order, releasing every root.
    pub(super) fn wire_rooted_sequence<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        roots: &[RootId],
    ) -> Result<(), JsError> {
        let mut result = Ok(());
        for root in roots {
            if result.is_ok() {
                let value = self.heap.root_value(*root).unwrap();
                result = self.wire_write(program, serializer, hooks, value);
            }
            self.heap.release_root(*root);
        }
        result
    }

    /// Own enumerable string keys, with array indices as numbers (`GetKeys` with
    /// `kKeepNumbers`); `skip_indices` drops the indices a dense array writes itself.
    pub(super) fn wire_enumerable_keys(
        &mut self,
        program: &ResidualProgram,
        object: Value,
        skip_indices: bool,
    ) -> Result<Vec<RootId>, JsError> {
        let object_root = self.heap.root(object);
        let keys = self.object_own_key_values(program, object);
        let mut selected = Vec::new();
        let result = keys.and_then(|keys| {
            let keys: Vec<RootId> = keys.into_iter().map(|key| self.heap.root(key)).collect();
            let mut outcome = Ok(());
            for key_root in &keys {
                let key = self.heap.root_value(*key_root).unwrap();
                let Some(name) = self.heap.string(key).cloned() else {
                    continue;
                };
                let atom = self.intern_js_atom(&name);
                if outcome.is_err()
                    || self.is_private_name(atom)
                    || (skip_indices
                        && super::super::object_static::array_index(&name.to_string()).is_some())
                {
                    continue;
                }
                let object = self.heap.root_value(object_root).unwrap();
                match self.ordinary_own_property(program, object, key) {
                    Ok(Some((_, attributes))) if attributes.enumerable => {
                        selected.push(self.heap.root(key))
                    }
                    Ok(_) => {}
                    Err(error) => outcome = Err(error),
                }
            }
            for key in keys {
                self.heap.release_root(key);
            }
            outcome
        });
        self.heap.release_root(object_root);
        match result {
            Ok(()) => Ok(selected),
            Err(error) => {
                self.release_wire_roots(&mut selected);
                Err(error)
            }
        }
    }

    /// `WriteJSObjectPropertiesSlow`: each key still present, then its value; the count
    /// written. Releases the key roots.
    pub(super) fn wire_properties<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        object: Value,
        keys: &[RootId],
    ) -> Result<u32, JsError> {
        let object_root = self.heap.root(object);
        let mut written = 0;
        let mut result = Ok(());
        for key_root in keys {
            if result.is_ok() {
                result = (|| {
                    let object = self.heap.root_value(object_root).unwrap();
                    let key = self.heap.root_value(*key_root).unwrap();
                    if self.ordinary_own_property(program, object, key)?.is_none() {
                        return Ok(());
                    }
                    let value = self.get_index(program, object, key)?;
                    self.wire_property_value(program, serializer, hooks, *key_root, value)?;
                    written += 1;
                    Ok(())
                })();
            }
            self.heap.release_root(*key_root);
        }
        self.heap.release_root(object_root);
        result.map(|()| written)
    }

    /// One property's value, written after its key; the key root stays with the caller.
    fn wire_property_value<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        key_root: RootId,
        value: Value,
    ) -> Result<(), JsError> {
        let value_root = self.heap.root(value);
        let key = self.heap.root_value(key_root).unwrap();
        let outcome = self
            .wire_property_key(program, serializer, hooks, key)
            .and_then(|()| {
                let value = self.heap.root_value(value_root).unwrap();
                self.wire_write(program, serializer, hooks, value)
            });
        self.heap.release_root(value_root);
        outcome
    }

    /// Array index keys are numbers on the wire.
    pub(super) fn wire_property_key<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        key: Value,
    ) -> Result<(), JsError> {
        if let Some(name) = self.heap.string(key)
            && let Some(index) = super::super::object_static::array_index(&name.to_string())
        {
            put_number(&serializer.output, f64::from(index));
            return Ok(());
        }
        self.wire_write(program, serializer, hooks, key)
    }

    /// `WriteJSArray`: arrays whose elements are all present data properties are dense,
    /// others sparse key/value lists.
    pub(super) fn wire_array<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        array: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        let length = self.own_array_length(array).unwrap_or_default();
        let dense = self.heap.sparse_length(array).is_none()
            && self.heap.array_elements(array).is_some_and(|elements| {
                elements.len() == length && elements.iter().all(|element| !element.is_deleted())
            })
            && (0..length).all(|index| self.array_descriptor(array, index).is_none());
        if !dense {
            put_tag(&output, tag::BEGIN_SPARSE_JS_ARRAY);
            put_varint(&output, length as u64);
            let keys = self.wire_enumerable_keys(program, array, false)?;
            let written = self.wire_properties(program, serializer, hooks, array, &keys)?;
            put_tag(&output, tag::END_SPARSE_JS_ARRAY);
            put_varint(&output, u64::from(written));
            put_varint(&output, length as u64);
            return Ok(());
        }
        put_tag(&output, tag::BEGIN_DENSE_JS_ARRAY);
        put_varint(&output, length as u64);
        let array = self.wire_dense_elements(program, serializer, hooks, &output, array, length)?;
        let keys = self.wire_enumerable_keys(program, array, true)?;
        let written = self.wire_properties(program, serializer, hooks, array, &keys)?;
        put_tag(&output, tag::END_DENSE_JS_ARRAY);
        put_varint(&output, u64::from(written));
        put_varint(&output, length as u64);
        Ok(())
    }

    /// A numeric array holding any non-Smi has double elements: all of its numbers write as doubles.
    fn dense_elements_are_doubles(&self, array: Value) -> bool {
        self.heap.array_elements(array).is_some_and(|elements| {
            elements.iter().all(|element| element.as_number().is_some())
                && elements
                    .iter()
                    .any(|element| element.as_number().and_then(smi).is_none())
        })
    }

    /// The elements of a dense array, in index order; returns the array as it stands
    /// afterwards, for the properties that follow.
    fn wire_dense_elements<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        output: &WireOutput,
        array: Value,
        length: usize,
    ) -> Result<Value, JsError> {
        let doubles = self.dense_elements_are_doubles(array);
        let array_root = self.heap.root(array);
        let mut result = Ok(());
        for index in 0..length {
            // Writing earlier elements can run getters that change this array.
            let array = self.heap.root_value(array_root).unwrap();
            let element = self
                .heap
                .array_elements(array)
                .and_then(|elements| elements.get(index))
                .filter(|element| !element.is_deleted());
            result = match element {
                None if !self.has_own_array_index(array, index) => {
                    put_tag(output, tag::THE_HOLE);
                    Ok(())
                }
                None => {
                    let key = self.heap.alloc_string(index.to_string().as_str().into());
                    self.get_index(program, array, key)
                        .and_then(|element| self.wire_write(program, serializer, hooks, element))
                }
                Some(element) if doubles && element.as_number().is_some() => {
                    put_tag(output, tag::DOUBLE);
                    put_double(output, element.as_number().unwrap());
                    Ok(())
                }
                Some(element) => self.wire_write(program, serializer, hooks, element),
            };
            if result.is_err() {
                break;
            }
        }
        let array = self.heap.root_value(array_root).unwrap();
        self.heap.release_root(array_root);
        result?;
        Ok(array)
    }

    /// `WriteJSError`: prototype, message and stack, then a cause that may refer back.
    pub(super) fn wire_error<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        error: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        let error_root = self.heap.root(error);
        let mut fields = [None, None];
        for (index, name) in ["message", "cause"].into_iter().enumerate() {
            let key = self.heap.alloc_string(name.into());
            let error = self.heap.root_value(error_root).unwrap();
            if let Some((value, attributes)) = self.ordinary_own_property(program, error, key)?
                && !attributes.accessor
            {
                fields[index] = Some(self.heap.root(value));
            }
        }
        let result = self.wire_error_body(program, serializer, hooks, &output, error_root, &fields);
        for root in fields.into_iter().flatten().chain([error_root]) {
            self.heap.release_root(root);
        }
        result
    }

    /// The written form of `WriteJSError` once its message and cause are rooted.
    fn wire_error_body<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        output: &WireOutput,
        error_root: RootId,
        fields: &[Option<RootId>; 2],
    ) -> Result<(), JsError> {
        put_tag(output, tag::ERROR);
        let name_atom = self.intern_atom("name");
        let error = self.heap.root_value(error_root).unwrap();
        let name = self.get_property(program, error, name_atom)?;
        let name = self.to_string(program, name)?;
        if let Some((_, _, prototype)) = ERROR_PROTOTYPES
            .iter()
            .find(|(candidate, _, _)| *candidate == name)
        {
            put_varint(output, u64::from(*prototype));
        }
        if let Some(message) = fields[0] {
            let message = self.heap.root_value(message).unwrap();
            let message = self.coerce_js_string(program, message)?;
            put_varint(output, u64::from(error_tag::MESSAGE));
            put_string(output, message.units());
        }
        let stack_atom = self.intern_atom("stack");
        let error = self.heap.root_value(error_root).unwrap();
        let stack = self.get_property(program, error, stack_atom)?;
        if let Some(stack) = self.heap.string(stack).cloned() {
            put_varint(output, u64::from(error_tag::STACK));
            put_string(output, stack.units());
        }
        if let Some(cause) = fields[1] {
            put_varint(output, u64::from(error_tag::CAUSE));
            let cause = self.heap.root_value(cause).unwrap();
            self.wire_write(program, serializer, hooks, cause)?;
        }
        put_varint(output, u64::from(error_tag::END));
        Ok(())
    }
}
