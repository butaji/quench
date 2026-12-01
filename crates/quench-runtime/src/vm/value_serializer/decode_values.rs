//! value serializer: decode values.

use super::*;

/// Slots a Map entry takes in the count the wire writes: its key and its value.
const MAP_ENTRY_SLOTS: u32 = 2;

impl Vm {
    /// Deserialize a message into this heap; `host_objects` replace the sender's in order.
    pub(crate) fn embedding_deserialize(
        &mut self,
        serialized: SerializedValue,
        host_objects: &[RootId],
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let host_objects = host_objects
            .iter()
            .map(|root| self.embedding_value(*root))
            .collect::<Result<Vec<_>, _>>()?;
        self.deserialize_message(&program, serialized, &host_objects)
    }

    pub(super) fn deserialize_message(
        &mut self,
        program: &ResidualProgram,
        serialized: SerializedValue,
        host_objects: &[Value],
    ) -> Result<Value, JsError> {
        let SerializedValue {
            bytes,
            transferred,
            shared,
        } = serialized;
        let mut deserializer = ValueDeserializer::new(Rc::new(RefCell::new(WireInput::new(bytes))));
        for (index, contents) in transferred.into_iter().enumerate() {
            let buffer = self.new_array_buffer_cell(
                contents.bytes.into(),
                false,
                contents.max_byte_length,
                contents.resizable,
                false,
            );
            self.wire_receive_array_buffer(&mut deserializer, index as u32, buffer);
        }
        let mut hooks = MessageHooks {
            host_objects: host_objects.to_vec(),
            shared,
        };
        let result = self
            .wire_read_header(program, &mut deserializer)
            .and_then(|()| self.wire_read_value(program, &mut deserializer, &mut hooks));
        // The result stays reachable from its own root until the deserializer releases.
        let result = result.map(|value| {
            let root = self.heap.root(value);
            (value, root)
        });
        self.release_wire_deserializer(&mut deserializer);
        result.map(|(value, root)| {
            self.heap.release_root(root);
            value
        })
    }

    pub(crate) fn release_wire_deserializer(&mut self, deserializer: &mut ValueDeserializer) {
        deserializer.objects.clear();
        deserializer.transfers.clear();
        self.release_wire_roots(&mut deserializer.roots);
    }

    /// `ReadValue`: one value, or "Unable to deserialize cloned data." for bad input.
    pub(crate) fn wire_read_value<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Result<Value, JsError> {
        match self.wire_read(program, deserializer, hooks) {
            Ok(value) => Ok(value),
            Err(ReadFailure::Thrown(error)) => Err(error),
            Err(ReadFailure::Invalid) => Err(self.plain_error(program, DESERIALIZATION_ERROR)),
        }
    }

    /// `ReadObject`: a value; an ArrayBuffer followed by a view tag yields the view.
    pub(super) fn wire_read<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let _stack = self.enter_stack()?;
        let value = self.wire_read_internal(program, deserializer, hooks)?;
        let view_follows = matches!(self.heap.get(value), Some(Cell::ArrayBuffer { .. }))
            && deserializer.input.borrow().peek_tag() == Some(tag::ARRAY_BUFFER_VIEW);
        if view_follows {
            deserializer.input.borrow_mut().read_tag();
            return self.wire_read_view(deserializer, value);
        }
        Ok(value)
    }

    pub(super) fn wire_add_object(
        &mut self,
        deserializer: &mut ValueDeserializer,
        id: u32,
        value: Value,
    ) -> RootId {
        let root = self.heap.root(value);
        deserializer.roots.push(root);
        let index = id as usize;
        if deserializer.objects.len() <= index {
            deserializer.objects.resize(index + 1, None);
        }
        deserializer.objects[index] = Some(root);
        root
    }

    pub(super) fn wire_next_id(deserializer: &ValueDeserializer) -> u32 {
        deserializer.objects.len() as u32
    }

    /// Reserve the next id before reading contents that may refer to it.
    pub(super) fn wire_reserve_id(deserializer: &mut ValueDeserializer) -> u32 {
        let id = Self::wire_next_id(deserializer);
        deserializer.objects.push(None);
        id
    }

    pub(super) fn wire_read_internal<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let tag = valid(deserializer.input.borrow_mut().read_tag())?;
        match tag {
            tag::VERIFY_OBJECT_COUNT => {
                valid(deserializer.input.borrow_mut().read_uint32())?;
                self.wire_read(program, deserializer, hooks)
            }
            tag::UNDEFINED
            | tag::NULL
            | tag::TRUE
            | tag::FALSE
            | tag::INT32
            | tag::UINT32
            | tag::DOUBLE
            | tag::BIGINT
            | tag::UTF8_STRING
            | tag::ONE_BYTE_STRING
            | tag::TWO_BYTE_STRING => self.wire_read_primitive(deserializer, tag),
            tag::OBJECT_REFERENCE => {
                let id = valid(deserializer.input.borrow_mut().read_uint32())? as usize;
                let root = valid(deserializer.objects.get(id).copied().flatten())?;
                Ok(self.heap.root_value(root).unwrap())
            }
            tag::BEGIN_JS_OBJECT
            | tag::BEGIN_SPARSE_JS_ARRAY
            | tag::BEGIN_DENSE_JS_ARRAY
            | tag::BEGIN_JS_MAP
            | tag::BEGIN_JS_SET => self.wire_read_container(program, deserializer, hooks, tag),
            tag::DATE
            | tag::TRUE_OBJECT
            | tag::FALSE_OBJECT
            | tag::NUMBER_OBJECT
            | tag::BIGINT_OBJECT
            | tag::STRING_OBJECT
            | tag::REGEXP => self.wire_read_exotic(program, deserializer, hooks, tag),
            tag::ARRAY_BUFFER
            | tag::RESIZABLE_ARRAY_BUFFER
            | tag::IMMUTABLE_ARRAY_BUFFER
            | tag::ARRAY_BUFFER_TRANSFER
            | tag::SHARED_ARRAY_BUFFER => self.wire_read_buffer(program, deserializer, hooks, tag),
            tag::ERROR => self.wire_read_error(program, deserializer, hooks),
            tag::HOST_OBJECT => self.wire_read_host_object(program, deserializer, hooks),
            _ => Err(ReadFailure::Invalid),
        }
    }

    /// The values that are their tag and payload alone: scalars, bigints and strings.
    fn wire_read_primitive(
        &mut self,
        deserializer: &mut ValueDeserializer,
        tag: u8,
    ) -> Read<Value> {
        match tag {
            tag::UNDEFINED => Ok(Value::UNDEFINED),
            tag::NULL => Ok(Value::NULL),
            tag::TRUE => Ok(Value::TRUE),
            tag::FALSE => Ok(Value::FALSE),
            tag::INT32 => Ok(Value::number(f64::from(valid(
                deserializer.input.borrow_mut().read_zigzag(),
            )?))),
            tag::UINT32 => Ok(Value::number(f64::from(valid(
                deserializer.input.borrow_mut().read_uint32(),
            )?))),
            tag::DOUBLE => Ok(Value::number(valid(
                deserializer.input.borrow_mut().read_double(),
            )?)),
            tag::BIGINT => self.wire_read_bigint(deserializer),
            tag::UTF8_STRING | tag::ONE_BYTE_STRING | tag::TWO_BYTE_STRING => {
                self.wire_read_string(deserializer, tag)
            }
            _ => Err(ReadFailure::Invalid),
        }
    }

    /// The object-like containers: plain objects, sparse and dense arrays, maps and sets.
    fn wire_read_container<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        match tag {
            tag::BEGIN_JS_OBJECT => {
                let id = Self::wire_reserve_id(deserializer);
                let object = self
                    .heap
                    .alloc_object(Self::empty_object(self.object_proto));
                let root = self.wire_add_object(deserializer, id, object);
                let count = self.wire_read_properties(
                    program,
                    deserializer,
                    hooks,
                    root,
                    tag::END_JS_OBJECT,
                )?;
                let expected = valid(deserializer.input.borrow_mut().read_uint32())?;
                if count != expected {
                    return Err(ReadFailure::Invalid);
                }
                Ok(self.heap.root_value(root).unwrap())
            }
            tag::BEGIN_SPARSE_JS_ARRAY => {
                let length = valid(deserializer.input.borrow_mut().read_uint32())?;
                let id = Self::wire_reserve_id(deserializer);
                let array = self.new_wire_array();
                let root = self.wire_add_object(deserializer, id, array);
                self.set_array_length(program, array, Value::number(f64::from(length)))?;
                let count = self.wire_read_properties(
                    program,
                    deserializer,
                    hooks,
                    root,
                    tag::END_SPARSE_JS_ARRAY,
                )?;
                self.wire_read_array_trailer(deserializer, count, length)?;
                Ok(self.heap.root_value(root).unwrap())
            }
            tag::BEGIN_DENSE_JS_ARRAY => self.wire_read_dense_array(program, deserializer, hooks),
            tag::BEGIN_JS_MAP | tag::BEGIN_JS_SET => {
                self.wire_read_collection(program, deserializer, hooks, tag)
            }
            _ => Err(ReadFailure::Invalid),
        }
    }

    /// `BEGIN_DENSE_JS_ARRAY`: the elements (holes skipped), then the extra properties.
    fn wire_read_dense_array<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let length = valid(deserializer.input.borrow_mut().read_uint32())?;
        if length as usize > deserializer.input.borrow().remaining() {
            return Err(ReadFailure::Invalid);
        }
        let id = Self::wire_reserve_id(deserializer);
        let array = self.new_wire_array();
        let root = self.wire_add_object(deserializer, id, array);
        self.set_array_length(program, array, Value::number(f64::from(length)))?;
        for index in 0..length {
            if deserializer.input.borrow().peek_tag() == Some(tag::THE_HOLE) {
                deserializer.input.borrow_mut().read_tag();
                continue;
            }
            let element = self.wire_read(program, deserializer, hooks)?;
            let key = self.heap.alloc_string(index.to_string().as_str().into());
            let array = self.heap.root_value(root).unwrap();
            if !self.define_own_property_record(
                program,
                array,
                key,
                PropertyDescriptorRecord::data(element),
            )? {
                return Err(ReadFailure::Invalid);
            }
        }
        let count =
            self.wire_read_properties(program, deserializer, hooks, root, tag::END_DENSE_JS_ARRAY)?;
        self.wire_read_array_trailer(deserializer, count, length)?;
        Ok(self.heap.root_value(root).unwrap())
    }

    /// `BEGIN_JS_MAP` and `BEGIN_JS_SET`: entries until their end tag, then the count they must match.
    fn wire_read_collection<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        let map = tag == tag::BEGIN_JS_MAP;
        let id = Self::wire_reserve_id(deserializer);
        let collection = self.alloc_wire_collection(map);
        let root = self.wire_add_object(deserializer, id, collection);
        let end = if map {
            tag::END_JS_MAP
        } else {
            tag::END_JS_SET
        };
        let mut length = 0u32;
        loop {
            if valid(deserializer.input.borrow().peek_tag())? == end {
                deserializer.input.borrow_mut().read_tag();
                break;
            }
            if map {
                let key = self.wire_read(program, deserializer, hooks)?;
                let key = self.heap.root(key);
                let value = self.wire_read(program, deserializer, hooks);
                let key_value = self.heap.root_value(key).unwrap();
                self.heap.release_root(key);
                let value = value?;
                let collection = self.heap.root_value(root).unwrap();
                self.call_collection_native(
                    program,
                    Native::MapSet,
                    collection,
                    &[key_value, value],
                )?;
                length += MAP_ENTRY_SLOTS;
            } else {
                let value = self.wire_read(program, deserializer, hooks)?;
                let collection = self.heap.root_value(root).unwrap();
                self.call_collection_native(program, Native::SetAdd, collection, &[value])?;
                length += 1;
            }
        }
        if valid(deserializer.input.borrow_mut().read_uint32())? != length {
            return Err(ReadFailure::Invalid);
        }
        Ok(self.heap.root_value(root).unwrap())
    }

    /// An empty Map, or an empty Set when `map` is false.
    fn alloc_wire_collection(&mut self, map: bool) -> Value {
        if map {
            let prototype = self.intrinsic_builtin_prototype(Native::Map);
            self.heap
                .alloc_map(Self::empty_object(prototype), Default::default())
        } else {
            let prototype = self.intrinsic_builtin_prototype(Native::Set);
            self.heap
                .alloc_set(Self::empty_object(prototype), Default::default())
        }
    }

    /// `DATE`, the primitive wrappers and `REGEXP`: the record's payload, then the object.
    fn wire_read_exotic<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        match tag {
            tag::DATE => {
                let milliseconds = valid(deserializer.input.borrow_mut().read_double())?;
                let id = Self::wire_reserve_id(deserializer);
                let prototype = self.intrinsic_builtin_prototype(Native::Date);
                let date = self.heap.alloc(Cell::Date {
                    milliseconds,
                    object: Box::new(Self::empty_object(prototype)),
                });
                self.wire_add_object(deserializer, id, date);
                Ok(date)
            }
            tag::TRUE_OBJECT
            | tag::FALSE_OBJECT
            | tag::NUMBER_OBJECT
            | tag::BIGINT_OBJECT
            | tag::STRING_OBJECT => self.wire_read_wrapper(program, deserializer, hooks, tag),
            tag::REGEXP => self.wire_read_regexp(program, deserializer, hooks),
            _ => Err(ReadFailure::Invalid),
        }
    }

    /// A boolean, number, bigint or string wrapper object around its primitive.
    fn wire_read_wrapper<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let inner = match tag {
            tag::TRUE_OBJECT => Value::TRUE,
            tag::FALSE_OBJECT => Value::FALSE,
            tag::NUMBER_OBJECT => {
                Value::number(valid(deserializer.input.borrow_mut().read_double())?)
            }
            tag::BIGINT_OBJECT => self.wire_read_bigint(deserializer)?,
            _ => {
                let text = self.wire_read_tagged_string(program, deserializer, hooks)?;
                self.heap.alloc_string(text)
            }
        };
        let wrapper = self.box_primitive_object(inner)?;
        self.wire_add_object(deserializer, id, wrapper);
        Ok(wrapper)
    }

    /// `REGEXP`: the source, then the flags as bits.
    fn wire_read_regexp<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let source = self.wire_read_tagged_string(program, deserializer, hooks)?;
        let bits = valid(deserializer.input.borrow_mut().read_uint32())?;
        let known = REGEXP_FLAG_BITS
            .iter()
            .fold(0u32, |mask, (_, bit)| mask | (1 << bit));
        if bits & !known != 0 || bits & (1 << REGEXP_LINEAR_BIT) != 0 {
            return Err(ReadFailure::Invalid);
        }
        let mut flags: Vec<char> = REGEXP_FLAG_BITS
            .iter()
            .filter(|(_, bit)| bits & (1 << bit) != 0)
            .map(|(flag, _)| *flag)
            .collect();
        flags.sort_unstable();
        let intrinsics = &self.realm.intrinsics.regexp_intrinsics[&self.realm.globals];
        let (prototype, constructor) = (intrinsics.prototype, intrinsics.constructor);
        let regexp = self.regexp_from_source(
            prototype,
            source,
            flags.into_iter().collect(),
            crate::heap::RegExpLegacyOwner::Enabled(constructor),
        )?;
        self.wire_add_object(deserializer, id, regexp);
        Ok(regexp)
    }

    /// The ArrayBuffer tags, and the transferred and shared buffers that stand in for one.
    fn wire_read_buffer<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        tag: u8,
    ) -> Read<Value> {
        match tag {
            tag::ARRAY_BUFFER | tag::RESIZABLE_ARRAY_BUFFER | tag::IMMUTABLE_ARRAY_BUFFER => {
                self.wire_read_array_buffer(deserializer, tag)
            }
            tag::ARRAY_BUFFER_TRANSFER => self.wire_read_transferred_buffer(deserializer),
            tag::SHARED_ARRAY_BUFFER => self.wire_read_shared_buffer(program, deserializer, hooks),
            _ => Err(ReadFailure::Invalid),
        }
    }

    /// An ArrayBuffer record: its length, its maximum when resizable, then its bytes.
    fn wire_read_array_buffer(
        &mut self,
        deserializer: &mut ValueDeserializer,
        tag: u8,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let mut input = deserializer.input.borrow_mut();
        let byte_length = valid(input.read_uint32())? as usize;
        let resizable = tag == tag::RESIZABLE_ARRAY_BUFFER;
        let max_byte_length = if resizable {
            valid(input.read_uint32())? as usize
        } else {
            byte_length
        };
        if byte_length > max_byte_length {
            return Err(ReadFailure::Invalid);
        }
        let bytes = valid(input.raw(byte_length))?.to_vec();
        drop(input);
        let buffer = self.new_array_buffer_cell(
            bytes.into(),
            false,
            max_byte_length,
            resizable,
            tag == tag::IMMUTABLE_ARRAY_BUFFER,
        );
        self.wire_add_object(deserializer, id, buffer);
        Ok(buffer)
    }

    /// `ARRAY_BUFFER_TRANSFER`: the buffer the transfer table holds under its index.
    fn wire_read_transferred_buffer(
        &mut self,
        deserializer: &mut ValueDeserializer,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let transfer = valid(deserializer.input.borrow_mut().read_uint32())?;
        let root = valid(deserializer.transfers.get(&transfer).copied())?;
        let buffer = self.heap.root_value(root).unwrap();
        self.wire_add_object(deserializer, id, buffer);
        Ok(buffer)
    }

    /// `SHARED_ARRAY_BUFFER`: the host's shared buffer, which must really be shared.
    fn wire_read_shared_buffer<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let clone_id = valid(deserializer.input.borrow_mut().read_uint32())?;
        let buffer = hooks.shared_array_buffer(self, program, clone_id)?;
        if !matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer { shared: true, .. })
        ) {
            return Err(ReadFailure::Invalid);
        }
        self.wire_add_object(deserializer, id, buffer);
        Ok(buffer)
    }
}
