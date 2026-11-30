//! value serializer: encode containers.

use super::*;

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
        if self.object_data(value).is_some_and(Object::is_arguments_object) {
            return Err(self.uncloneable_with(program, hooks, value));
        }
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
                return self.wire_primitive_wrapper(program, &output, hooks, value, inner);
            }
            put_tag(&output, tag::BEGIN_JS_OBJECT);
            let keys = self.wire_enumerable_keys(program, value, false)?;
            let written = self.wire_properties(program, serializer, hooks, value, &keys)?;
            put_tag(&output, tag::END_JS_OBJECT);
            put_varint(&output, u64::from(written));
            return Ok(());
        }
        if self.heap.array(value).is_some() {
            return self.wire_array(program, serializer, hooks, value);
        }
        enum Kind {
            Date(f64),
            RegExp(JsString, String),
            Map(Vec<Value>),
            Set(Vec<Value>),
            ArrayBuffer,
            View,
            Other,
        }
        let kind = match self.heap.get(value) {
            Some(Cell::Date { milliseconds, .. }) => Kind::Date(*milliseconds),
            Some(Cell::RegExp { meta, .. }) => Kind::RegExp(meta.source.clone(), meta.flags.text()),
            // Copy the entries first: serializing them can run guest code.
            _ if let Some(entries) = self.heap.map_entries(value) => Kind::Map(entries.iter().flat_map(|(key, value)| [key, value]).collect()),
            _ if let Some(entries) = self.heap.set_entries(value) => Kind::Set(entries.iter().collect()),
            Some(Cell::ArrayBuffer { .. }) => Kind::ArrayBuffer,
            Some(Cell::TypedArray { .. } | Cell::DataView { .. }) => Kind::View,
            _ => Kind::Other,
        };
        match kind {
            Kind::Date(milliseconds) => {
                put_tag(&output, tag::DATE);
                put_double(&output, milliseconds);
                Ok(())
            }
            Kind::RegExp(source, flags) => {
                let bits = flags
                    .chars()
                    .filter_map(|flag| REGEXP_FLAG_BITS.iter().find(|(name, _)| *name == flag))
                    .fold(0u32, |bits, (_, bit)| bits | (1 << bit));
                put_tag(&output, tag::REGEXP);
                put_string(&output, source.units());
                put_varint(&output, u64::from(bits));
                Ok(())
            }
            Kind::Map(entries) | Kind::Set(entries) => {
                let map = self.heap.is_map(value);
                let roots: Vec<RootId> = entries.into_iter().map(|entry| self.heap.root(entry)).collect();
                put_tag(&output, if map { tag::BEGIN_JS_MAP } else { tag::BEGIN_JS_SET });
                let written = self.wire_rooted_sequence(program, serializer, hooks, &roots);
                put_tag(&output, if map { tag::END_JS_MAP } else { tag::END_JS_SET });
                put_varint(&output, roots.len() as u64);
                written
            }
            Kind::ArrayBuffer => self.wire_array_buffer(program, serializer, hooks, value),
            Kind::View if serializer.views_as_host_objects => self.wire_host_object(program, serializer, hooks, value),
            Kind::View => self.wire_view(program, &output, hooks, value),
            Kind::Other => Err(self.uncloneable_with(program, hooks, value)),
        }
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
    pub(super) fn wire_enumerable_keys(&mut self, program: &ResidualProgram, object: Value, skip_indices: bool) -> Result<Vec<RootId>, JsError> {
        let object_root = self.heap.root(object);
        let keys = self.object_own_key_values(program, object);
        let mut selected = Vec::new();
        let result = keys.and_then(|keys| {
            let keys: Vec<RootId> = keys.into_iter().map(|key| self.heap.root(key)).collect();
            let mut outcome = Ok(());
            for key_root in &keys {
                let key = self.heap.root_value(*key_root).unwrap();
                let Some(name) = self.heap.string(key).cloned() else { continue };
                let atom = self.intern_js_atom(&name);
                if outcome.is_err() || self.is_private_name(atom) || (skip_indices && super::super::object_static::array_index(&name.to_string()).is_some()) {
                    continue;
                }
                let object = self.heap.root_value(object_root).unwrap();
                match self.ordinary_own_property(program, object, key) {
                    Ok(Some((_, attributes))) if attributes.enumerable => selected.push(self.heap.root(key)),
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
                    let value_root = self.heap.root(value);
                    let key = self.heap.root_value(*key_root).unwrap();
                    let outcome = self
                        .wire_property_key(program, serializer, hooks, key)
                        .and_then(|()| {
                            let value = self.heap.root_value(value_root).unwrap();
                            self.wire_write(program, serializer, hooks, value)
                        });
                    self.heap.release_root(value_root);
                    outcome?;
                    written += 1;
                    Ok(())
                })();
            }
            self.heap.release_root(*key_root);
        }
        self.heap.release_root(object_root);
        result.map(|()| written)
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
            && let Some(index) = super::super::object_static::array_index(&name.to_string()) {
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
        let elements = self.heap.array_elements(array).map(|elements| elements.to_vec()).unwrap_or_default();
        // A numeric array holding any non-Smi has double elements: all write as doubles.
        let doubles = elements.iter().all(|element| element.as_number().is_some())
            && elements.iter().any(|element| element.as_number().and_then(smi).is_none());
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
                    put_tag(&output, tag::THE_HOLE);
                    Ok(())
                }
                None => {
                    let key = self.heap.alloc_string(index.to_string().as_str().into());
                    self.get_index(program, array, key)
                        .and_then(|element| self.wire_write(program, serializer, hooks, element))
                }
                Some(element) if doubles && element.as_number().is_some() => {
                    put_tag(&output, tag::DOUBLE);
                    put_double(&output, element.as_number().unwrap());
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
        let keys = self.wire_enumerable_keys(program, array, true)?;
        let written = self.wire_properties(program, serializer, hooks, array, &keys)?;
        put_tag(&output, tag::END_DENSE_JS_ARRAY);
        put_varint(&output, u64::from(written));
        put_varint(&output, length as u64);
        Ok(())
    }

    pub(super) fn wire_array_buffer<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        buffer: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        let Some(Cell::ArrayBuffer { bytes, shared, detached, max_byte_length, resizable, immutable, .. }) = self.heap.get(buffer) else {
            unreachable!("dispatched as an ArrayBuffer");
        };
        let (shareable, shared, detached, length, max_byte_length, resizable, immutable) =
            (bytes.shared_backing().is_some(), *shared, *detached, bytes.len(), *max_byte_length, *resizable, *immutable);
        if shared {
            if !shareable {
                return Err(self.uncloneable_with(program, hooks, buffer));
            }
            let id = hooks.shared_array_buffer_id(self, program, buffer)?;
            put_tag(&output, tag::SHARED_ARRAY_BUFFER);
            put_varint(&output, u64::from(id));
            return Ok(());
        }
        if let Some(id) = serializer.transfers.get(&buffer) {
            put_tag(&output, tag::ARRAY_BUFFER_TRANSFER);
            put_varint(&output, u64::from(*id));
            return Ok(());
        }
        if detached {
            return Err(hooks.data_clone_error(self, program, DETACHED_MESSAGE));
        }
        if u32::try_from(length).is_err() || (resizable && u32::try_from(max_byte_length).is_err()) {
            return Err(self.uncloneable_with(program, hooks, buffer));
        }
        put_tag(&output, if resizable {
            tag::RESIZABLE_ARRAY_BUFFER
        } else if immutable {
            tag::IMMUTABLE_ARRAY_BUFFER
        } else {
            tag::ARRAY_BUFFER
        });
        put_varint(&output, length as u64);
        if resizable {
            put_varint(&output, max_byte_length as u64);
        }
        if let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get(buffer) {
            output.borrow_mut().extend_from_slice(&bytes.read());
        }
        Ok(())
    }

    /// `WriteJSArrayBufferView`; its buffer was written just before.
    pub(super) fn wire_view<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        output: &WireOutput,
        hooks: &mut D,
        view: Value,
    ) -> Result<(), JsError> {
        let (subtag, offset, byte_length, length_tracking, buffer) = match self.heap.get(view) {
            Some(Cell::TypedArray { object, buffer, length }) => {
                let (kind, offset, length, buffer) = (object.native.kind(), object.offset, *length, *buffer);
                // Only views on live resizable buffers can be out of bounds (V8's
                // `IsOutOfBounds`).
                let out_of_bounds = !self.array_buffer_detached(buffer)
                    && self.array_buffer_resizable(buffer)
                    && !matches!(self.heap.get(buffer), Some(Cell::ArrayBuffer { shared: true, .. }))
                    && self.typed_array_out_of_bounds(view);
                if out_of_bounds {
                    return Err(self.uncloneable_with(program, hooks, view));
                }
                let subtag = VIEW_TAGS.iter().find(|(candidate, _)| *candidate == kind).map(|(_, tag)| *tag).unwrap();
                // Length-tracking views carry no fixed length.
                let byte_length = length.get().map_or(0, |length| length * kind.width());
                (subtag, offset, byte_length, length.is_tracking(), buffer)
            }
            Some(Cell::DataView { object, buffer, length }) => {
                let (offset, length, buffer) = (object.offset, *length, *buffer);
                let required = length.get().unwrap_or(0);
                if self.array_buffer_resizable(buffer) && self.array_buffer_out_of_bounds(buffer, offset, required) {
                    return Err(self.uncloneable_with(program, hooks, view));
                }
                (DATA_VIEW_TAG, offset, required, length.is_tracking(), buffer)
            }
            _ => unreachable!("dispatched as a view"),
        };
        let backed_by_resizable = self.array_buffer_resizable(buffer) && !matches!(self.heap.get(buffer), Some(Cell::ArrayBuffer { shared: true, .. }));
        put_tag(output, tag::ARRAY_BUFFER_VIEW);
        put_varint(output, u64::from(subtag));
        put_varint(output, offset as u64);
        put_varint(output, byte_length as u64);
        let flags = (if length_tracking { VIEW_LENGTH_TRACKING } else { 0 })
            | (if backed_by_resizable { VIEW_BACKED_BY_RESIZABLE } else { 0 });
        put_varint(output, u64::from(flags));
        Ok(())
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
        let result = (|| {
            put_tag(&output, tag::ERROR);
            let name_atom = self.intern_atom("name");
            let error = self.heap.root_value(error_root).unwrap();
            let name = self.get_property(program, error, name_atom)?;
            let name = self.to_string(program, name)?;
            if let Some((_, _, prototype)) = ERROR_PROTOTYPES.iter().find(|(candidate, _, _)| *candidate == name) {
                put_varint(&output, u64::from(*prototype));
            }
            if let Some(message) = fields[0] {
                let message = self.heap.root_value(message).unwrap();
                let message = self.coerce_js_string(program, message)?;
                put_varint(&output, u64::from(error_tag::MESSAGE));
                put_string(&output, message.units());
            }
            let stack_atom = self.intern_atom("stack");
            let error = self.heap.root_value(error_root).unwrap();
            let stack = self.get_property(program, error, stack_atom)?;
            if let Some(stack) = self.heap.string(stack).cloned() {
                put_varint(&output, u64::from(error_tag::STACK));
                put_string(&output, stack.units());
            }
            if let Some(cause) = fields[1] {
                put_varint(&output, u64::from(error_tag::CAUSE));
                let cause = self.heap.root_value(cause).unwrap();
                self.wire_write(program, serializer, hooks, cause)?;
            }
            put_varint(&output, u64::from(error_tag::END));
            Ok(())
        })();
        for root in fields.into_iter().flatten().chain([error_root]) {
            self.heap.release_root(root);
        }
        result
    }
}
