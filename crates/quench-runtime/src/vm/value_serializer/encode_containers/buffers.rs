//! value serializer: encode array buffers and views.

use super::*;

/// The wire description of a view: subtag, offset, byte length, length tracking and buffer.
struct ViewShape {
    subtag: u8,
    offset: usize,
    byte_length: usize,
    length_tracking: bool,
    buffer: Value,
}

/// The facts of an ArrayBuffer that its wire form reads, copied out before any hook runs.
struct ArrayBufferFacts {
    shareable: bool,
    shared: bool,
    detached: bool,
    length: usize,
    max_byte_length: usize,
    resizable: bool,
    immutable: bool,
}

/// `WriteJSArrayBuffer`'s header: the tag, then the length, and the maximum when resizable.
fn put_array_buffer_header(
    output: &WireOutput,
    resizable: bool,
    immutable: bool,
    length: usize,
    max_byte_length: usize,
) {
    put_tag(
        output,
        if resizable {
            tag::RESIZABLE_ARRAY_BUFFER
        } else if immutable {
            tag::IMMUTABLE_ARRAY_BUFFER
        } else {
            tag::ARRAY_BUFFER
        },
    );
    put_varint(output, length as u64);
    if resizable {
        put_varint(output, max_byte_length as u64);
    }
}

impl Vm {
    pub(super) fn wire_array_buffer<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        buffer: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        let facts = self.array_buffer_facts(buffer);
        if self.wire_buffer_reference(program, serializer, hooks, buffer, &facts, &output)? {
            return Ok(());
        }
        let ArrayBufferFacts {
            detached,
            length,
            max_byte_length,
            resizable,
            immutable,
            ..
        } = facts;
        if detached {
            return Err(hooks.data_clone_error(self, program, DETACHED_MESSAGE));
        }
        if u32::try_from(length).is_err() || (resizable && u32::try_from(max_byte_length).is_err())
        {
            return Err(self.uncloneable_with(program, hooks, buffer));
        }
        put_array_buffer_header(&output, resizable, immutable, length, max_byte_length);
        if let Some(Cell::ArrayBuffer { bytes, .. }) = self.core.heap.get(buffer) {
            output.borrow_mut().extend_from_slice(&bytes.read());
        }
        Ok(())
    }

    fn array_buffer_facts(&self, buffer: Value) -> ArrayBufferFacts {
        let Some(Cell::ArrayBuffer {
            bytes,
            shared,
            detached,
            max_byte_length,
            resizable,
            immutable,
            ..
        }) = self.core.heap.get(buffer)
        else {
            unreachable!("dispatched as an ArrayBuffer");
        };
        ArrayBufferFacts {
            shareable: bytes.shared_backing().is_some(),
            shared: *shared,
            detached: *detached,
            length: bytes.len(),
            max_byte_length: *max_byte_length,
            resizable: *resizable,
            immutable: *immutable,
        }
    }

    /// Writes a shared buffer by its id, or a buffer already transferred by its index;
    /// returns whether it wrote one of the two.
    fn wire_buffer_reference<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &ValueSerializer,
        hooks: &mut D,
        buffer: Value,
        facts: &ArrayBufferFacts,
        output: &WireOutput,
    ) -> Result<bool, JsError> {
        if facts.shared {
            if !facts.shareable {
                return Err(self.uncloneable_with(program, hooks, buffer));
            }
            let id = hooks.shared_array_buffer_id(self, program, buffer)?;
            put_tag(output, tag::SHARED_ARRAY_BUFFER);
            put_varint(output, u64::from(id));
            return Ok(true);
        }
        if let Some(id) = serializer.transfers.get(&buffer) {
            put_tag(output, tag::ARRAY_BUFFER_TRANSFER);
            put_varint(output, u64::from(*id));
            return Ok(true);
        }
        Ok(false)
    }

    /// `WriteJSArrayBufferView`; its buffer was written just before.
    pub(super) fn wire_view<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        output: &WireOutput,
        hooks: &mut D,
        view: Value,
    ) -> Result<(), JsError> {
        let shape = match self.core.heap.get(view) {
            Some(Cell::TypedArray { .. }) => self.typed_array_shape(program, hooks, view)?,
            Some(Cell::DataView { .. }) => self.data_view_shape(program, hooks, view)?,
            _ => unreachable!("dispatched as a view"),
        };
        let ViewShape {
            subtag,
            offset,
            byte_length,
            length_tracking,
            buffer,
        } = shape;
        let backed_by_resizable = self.view_buffer_resizable(buffer);
        put_tag(output, tag::ARRAY_BUFFER_VIEW);
        put_varint(output, u64::from(subtag));
        put_varint(output, offset as u64);
        put_varint(output, byte_length as u64);
        let flags = view_flags(length_tracking, backed_by_resizable);
        put_varint(output, u64::from(flags));
        Ok(())
    }

    /// Whether the buffer a view is over is resizable and not shared.
    fn view_buffer_resizable(&self, buffer: Value) -> bool {
        self.array_buffer_resizable(buffer)
            && !matches!(
                self.core.heap.get(buffer),
                Some(Cell::ArrayBuffer { shared: true, .. })
            )
    }

    /// The shape of a typed array view; a view out of bounds on a live resizable buffer
    /// is not cloneable.
    fn typed_array_shape<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        hooks: &mut D,
        view: Value,
    ) -> Result<ViewShape, JsError> {
        let Some(Cell::TypedArray {
            object,
            buffer,
            length,
        }) = self.core.heap.get(view)
        else {
            unreachable!("dispatched as a view");
        };
        let (kind, offset, length, buffer) =
            (object.native.kind(), object.offset, *length, *buffer);
        // Only views on live resizable buffers can be out of bounds (V8's
        // `IsOutOfBounds`).
        let out_of_bounds = !self.array_buffer_detached(buffer)
            && self.view_buffer_resizable(buffer)
            && self.typed_array_out_of_bounds(view);
        if out_of_bounds {
            return Err(self.uncloneable_with(program, hooks, view));
        }
        // Length-tracking views carry no fixed length.
        let byte_length = length.get().map_or(0, |length| length * kind.width());
        Ok(ViewShape {
            subtag: typed_array_subtag(kind),
            offset,
            byte_length,
            length_tracking: length.is_tracking(),
            buffer,
        })
    }

    /// The shape of a DataView; a view out of bounds on a resizable buffer is not cloneable.
    fn data_view_shape<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        hooks: &mut D,
        view: Value,
    ) -> Result<ViewShape, JsError> {
        let Some(Cell::DataView {
            object,
            buffer,
            length,
        }) = self.core.heap.get(view)
        else {
            unreachable!("dispatched as a view");
        };
        let (offset, length, buffer) = (object.offset, *length, *buffer);
        let required = length.get().unwrap_or(0);
        if self.array_buffer_resizable(buffer)
            && self.array_buffer_out_of_bounds(buffer, offset, required)
        {
            return Err(self.uncloneable_with(program, hooks, view));
        }
        Ok(ViewShape {
            subtag: DATA_VIEW_TAG,
            offset,
            byte_length: required,
            length_tracking: length.is_tracking(),
            buffer,
        })
    }
}

/// The wire subtag of a typed array kind.
fn typed_array_subtag(kind: TypedArrayKind) -> u8 {
    VIEW_TAGS
        .iter()
        .find(|(candidate, _)| *candidate == kind)
        .map(|(_, tag)| *tag)
        .unwrap()
}

/// The wire flags of a view: whether its length tracks its resizable buffer, and whether the buffer is resizable.
fn view_flags(length_tracking: bool, backed_by_resizable: bool) -> u32 {
    (if length_tracking {
        VIEW_LENGTH_TRACKING
    } else {
        0
    }) | (if backed_by_resizable {
        VIEW_BACKED_BY_RESIZABLE
    } else {
        0
    })
}
