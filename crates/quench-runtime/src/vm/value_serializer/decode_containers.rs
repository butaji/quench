//! value serializer: decode containers.

use super::*;

impl Vm {
    /// `ReadHeader`, rejecting the header-less and pre-13 legacy formats.
    pub(crate) fn wire_read_header(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
    ) -> Result<(), JsError> {
        let mut input = deserializer.input.borrow_mut();
        let version = if input.bytes.get(input.position) == Some(&tag::VERSION) {
            input.position += 1;
            input.read_uint32()
        } else {
            Some(0)
        };
        match version {
            Some(version)
                if (MINIMUM_NON_LEGACY_VERSION..=WIRE_FORMAT_VERSION).contains(&version) =>
            {
                input.version = version;
                Ok(())
            }
            _ => {
                drop(input);
                Err(self.plain_error(program, VERSION_ERROR))
            }
        }
    }

    pub(super) fn plain_error(&mut self, program: &ResidualProgram, message: &str) -> JsError {
        let text = self.core.heap.alloc_string(message.into());
        match self.construct_error_native(program, Native::Error, &[text]) {
            Ok(error) => JsError::thrown(error, message.into()),
            Err(error) => error,
        }
    }

    pub(super) fn wire_read_string(
        &mut self,
        deserializer: &mut ValueDeserializer,
        tag: u8,
    ) -> Read<Value> {
        let mut input = deserializer.input.borrow_mut();
        let length = valid(input.read_uint32())? as usize;
        let bytes = valid(input.raw(length))?;
        let text = match tag {
            tag::UTF8_STRING => JsString::from_str(&String::from_utf8_lossy(bytes)),
            tag::ONE_BYTE_STRING => {
                let units: Vec<u16> = bytes.iter().map(|byte| u16::from(*byte)).collect();
                JsString::from_units(&units)
            }
            _ => {
                if !length.is_multiple_of(std::mem::size_of::<u16>()) {
                    return Err(ReadFailure::Invalid);
                }
                let units: Vec<u16> = bytes
                    .as_chunks::<{ std::mem::size_of::<u16>() }>()
                    .0
                    .iter()
                    .map(|pair| u16::from_ne_bytes(*pair))
                    .collect();
                JsString::from_units(&units)
            }
        };
        drop(input);
        Ok(self.core.heap.alloc_string(text))
    }

    /// `ReadString`: a string record.
    pub(super) fn wire_read_tagged_string<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<JsString> {
        let value = self.wire_read(program, deserializer, hooks)?;
        self.core
            .heap
            .string(value)
            .cloned()
            .ok_or(ReadFailure::Invalid)
    }

    pub(super) fn wire_read_bigint(&mut self, deserializer: &mut ValueDeserializer) -> Read<Value> {
        let mut input = deserializer.input.borrow_mut();
        let bitfield = valid(input.read_uint32())?;
        let length = (bitfield >> BIGINT_LENGTH_SHIFT) as usize;
        let digits = valid(input.raw(length))?;
        let magnitude = num_bigint::BigUint::from_bytes_le(digits);
        let sign = if bitfield & BIGINT_SIGN_BIT != 0 {
            num_bigint::Sign::Minus
        } else {
            num_bigint::Sign::Plus
        };
        let value = num_bigint::BigInt::from_biguint(sign, magnitude);
        drop(input);
        Ok(self.core.heap.alloc(Cell::bigint(value)))
    }

    pub(super) fn wire_read_host_object<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let input = deserializer.input.clone();
        let object = match hooks.read_host_object(self, program, &input)? {
            HostObjectRead::Object(object) => object,
            HostObjectRead::NextValue => self.wire_read(program, deserializer, hooks)?,
        };
        if !self.is_object_like(object) {
            return Err(ReadFailure::Invalid);
        }
        self.wire_add_object(deserializer, id, object);
        Ok(object)
    }

    pub(super) fn new_wire_array(&mut self) -> Value {
        let prototype = self.array_prototype_for_realm(self.core.realm.globals);
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(prototype),
            Vec::new(),
        ))
    }

    pub(super) fn wire_read_array_trailer(
        &mut self,
        deserializer: &mut ValueDeserializer,
        count: u32,
        length: u32,
    ) -> Read<()> {
        let mut input = deserializer.input.borrow_mut();
        let expected_count = valid(input.read_uint32())?;
        let expected_length = valid(input.read_uint32())?;
        if count != expected_count || length != expected_length {
            return Err(ReadFailure::Invalid);
        }
        Ok(())
    }

    /// `ReadJSObjectProperties`: key/value pairs until `end`; keys are strings or numbers,
    /// each defined once.
    pub(super) fn wire_read_properties<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        target: RootId,
        end: u8,
    ) -> Read<u32> {
        let mut count = 0;
        loop {
            if valid(deserializer.input.borrow().peek_tag())? == end {
                deserializer.input.borrow_mut().read_tag();
                return Ok(count);
            }
            let key = self.wire_read(program, deserializer, hooks)?;
            if key.as_number().is_none() && !self.core.heap.is_string(key) {
                return Err(ReadFailure::Invalid);
            }
            let key = self.to_property_key(program, key)?;
            let key = self.core.heap.root(key);
            let value = self.wire_read(program, deserializer, hooks);
            let key_value = self.core.heap.root_value(key).unwrap();
            self.core.heap.release_root(key);
            let value = value?;
            self.wire_define_fresh_property(program, target, key_value, value)?;
            count += 1;
        }
    }

    /// Defines `key` on the object `target` as a data property holding `value`; a key the object
    /// already owns is invalid input.
    fn wire_define_fresh_property(
        &mut self,
        program: &ResidualProgram,
        target: RootId,
        key: Value,
        value: Value,
    ) -> Read<()> {
        let object = self.core.heap.root_value(target).unwrap();
        if self.ordinary_own_property(program, object, key)?.is_some()
            || !self.define_own_property_record(
                program,
                object,
                key,
                PropertyDescriptorRecord::data(value),
            )?
        {
            return Err(ReadFailure::Invalid);
        }
        Ok(())
    }

    /// `BEGIN_JS_OBJECT`: a plain object, its properties, then the count they must match.
    pub(super) fn wire_read_plain_object<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let object = self
            .heap
            .alloc_object(Self::empty_object(self.prototypes.object_proto));
        let root = self.wire_add_object(deserializer, id, object);
        let count =
            self.wire_read_properties(program, deserializer, hooks, root, tag::END_JS_OBJECT)?;
        let expected = valid(deserializer.input.borrow_mut().read_uint32())?;
        if count != expected {
            return Err(ReadFailure::Invalid);
        }
        Ok(self.core.heap.root_value(root).unwrap())
    }

    /// `BEGIN_SPARSE_JS_ARRAY`: an array of the length it names, its properties, then the trailer.
    pub(super) fn wire_read_sparse_array<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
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
        Ok(self.core.heap.root_value(root).unwrap())
    }

    /// `ReadJSArrayBufferView` over the buffer just read.
    pub(super) fn wire_read_view(
        &mut self,
        deserializer: &mut ValueDeserializer,
        buffer: Value,
    ) -> Read<Value> {
        let Some(Cell::ArrayBuffer {
            bytes,
            shared,
            resizable,
            ..
        }) = self.core.heap.get(buffer)
        else {
            return Err(ReadFailure::Invalid);
        };
        let (buffer_length, shared, resizable) = (bytes.len(), *shared, *resizable);
        let mut input = deserializer.input.borrow_mut();
        let subtag = valid(input.read_byte_varint())?;
        let offset = valid(input.read_uint32())? as usize;
        let byte_length = valid(input.read_uint32())? as usize;
        if offset > buffer_length || byte_length > buffer_length - offset {
            return Err(ReadFailure::Invalid);
        }
        let flags = if input.version >= VERSION_VIEW_FLAGS {
            valid(input.read_uint32())?
        } else {
            0
        };
        drop(input);
        let id = Self::wire_reserve_id(deserializer);
        let length_tracking = flags & VIEW_LENGTH_TRACKING != 0;
        let backed_by_resizable = flags & VIEW_BACKED_BY_RESIZABLE != 0;
        if view_flags_conflict(resizable, shared, length_tracking, backed_by_resizable) {
            return Err(ReadFailure::Invalid);
        }
        let view = self.alloc_view(subtag, buffer, offset, byte_length, length_tracking)?;
        self.wire_add_object(deserializer, id, view);
        Ok(view)
    }

    /// The view object over `buffer`: a DataView for the DataView tag, else the typed array of its kind.
    fn alloc_view(
        &mut self,
        subtag: u8,
        buffer: Value,
        offset: usize,
        byte_length: usize,
        length_tracking: bool,
    ) -> Read<Value> {
        if subtag == DATA_VIEW_TAG {
            self.alloc_wire_data_view(buffer, offset, byte_length, length_tracking)
        } else {
            self.alloc_wire_typed_view(subtag, buffer, offset, byte_length, length_tracking)
        }
    }

    /// A DataView over `buffer`, materializing the DataView intrinsic first.
    fn alloc_wire_data_view(
        &mut self,
        buffer: Value,
        offset: usize,
        byte_length: usize,
        length_tracking: bool,
    ) -> Read<Value> {
        let program = self.embedding_program()?;
        self.materialize_global_intrinsic(&program, "DataView")?;
        let prototype = self.intrinsic_builtin_prototype(Native::DataView);
        Ok(self.core.heap.alloc(Cell::DataView {
            object: Box::new(crate::heap::BufferViewObject {
                native: Default::default(),
                object: Self::empty_object(prototype),
                offset,
            }),
            buffer,
            length: crate::heap::ViewLength::new(byte_length, length_tracking),
        }))
    }

    /// A typed array over `buffer` of the kind `subtag` names; its offset and length must be whole
    /// elements.
    fn alloc_wire_typed_view(
        &mut self,
        subtag: u8,
        buffer: Value,
        offset: usize,
        byte_length: usize,
        length_tracking: bool,
    ) -> Read<Value> {
        let kind = valid(
            VIEW_TAGS
                .iter()
                .find(|(_, tag)| *tag == subtag)
                .map(|(kind, _)| *kind),
        )?;
        if !offset.is_multiple_of(kind.width()) || !byte_length.is_multiple_of(kind.width()) {
            return Err(ReadFailure::Invalid);
        }
        let prototype = self.typed_array_proto(kind);
        Ok(self.core.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(prototype),
                offset,
            }),
            buffer,
            length: crate::heap::ViewLength::new(byte_length / kind.width(), length_tracking),
        }))
    }

    /// The `message` property of a decoded error.
    fn set_decoded_error_message(&mut self, root: RootId, message: JsString) -> Read<()> {
        let message = self.core.heap.alloc_string(message);
        let error = self.core.heap.root_value(root).unwrap();
        self.set_builtin_value_named(error, "message", message)?;
        Ok(())
    }

    /// `ReadJSError`.
    pub(super) fn wire_read_error<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
    ) -> Read<Value> {
        let id = Self::wire_reserve_id(deserializer);
        let (native, mut tag) = read_error_constructor(deserializer)?;
        let mut message = None;
        if tag == error_tag::MESSAGE {
            message = Some(self.wire_read_tagged_string(program, deserializer, hooks)?);
            tag = next_error_tag(deserializer)?;
        }
        let mut stack = Value::UNDEFINED;
        if tag == error_tag::STACK {
            let text = self.wire_read_tagged_string(program, deserializer, hooks)?;
            stack = self.core.heap.alloc_string(text);
            tag = next_error_tag(deserializer)?;
        }
        let prototype = self.intrinsic_builtin_prototype(native);
        let error = self.core.heap.alloc_object(Object::error(prototype));
        let root = self.wire_add_object(deserializer, id, error);
        self.install_error_stack(program, error, StackData::Formatted(stack))?;
        if let Some(message) = message {
            self.set_decoded_error_message(root, message)?;
        }
        if tag == error_tag::CAUSE {
            tag = self.wire_read_error_cause(program, deserializer, hooks, root)?;
        }
        if tag != error_tag::END {
            return Err(ReadFailure::Invalid);
        }
        Ok(self.core.heap.root_value(root).unwrap())
    }

    /// The `cause` of a decoded error: the value read next, then the tag after it.
    fn wire_read_error_cause<D: ReadHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        deserializer: &mut ValueDeserializer,
        hooks: &mut D,
        root: RootId,
    ) -> Read<u8> {
        let cause = self.wire_read(program, deserializer, hooks)?;
        let error = self.core.heap.root_value(root).unwrap();
        self.set_builtin_value_named(error, "cause", cause)?;
        next_error_tag(deserializer)
    }
}

/// The next tag byte of an error record.
fn next_error_tag(deserializer: &mut ValueDeserializer) -> Read<u8> {
    valid(deserializer.input.borrow_mut().read_byte_varint())
}

/// The native constructor an error record names (`Error` when no native error owns its tag), and
/// the tag that follows it.
fn read_error_constructor(deserializer: &mut ValueDeserializer) -> Read<(Native, u8)> {
    let mut tag = next_error_tag(deserializer)?;
    let mut native = Native::Error;
    if let Some((_, constructor, _)) = ERROR_PROTOTYPES
        .iter()
        .find(|(_, _, prototype)| *prototype == tag)
    {
        native = *constructor;
        tag = next_error_tag(deserializer)?;
    }
    Ok((native, tag))
}

/// Whether a view's flags contradict the buffer it is over.
fn view_flags_conflict(
    resizable: bool,
    shared: bool,
    length_tracking: bool,
    backed_by_resizable: bool,
) -> bool {
    ((backed_by_resizable || length_tracking) && !resizable)
        || (backed_by_resizable && shared)
        || (resizable && !shared && !backed_by_resizable)
}
