use super::*;

impl Vm {
    /// The root of the `byteOffset` and of the `length` arguments of a typed array over a buffer.
    pub(super) fn buffer_view_arguments(
        &mut self,
        args: &[Value],
        buffer_source: bool,
    ) -> (Option<RootId>, Option<RootId>) {
        let offset = buffer_source
            .then(|| {
                args.get(BYTE_OFFSET_ARGUMENT)
                    .map(|value| self.heap.root(*value))
            })
            .flatten();
        let requested_length = buffer_source
            .then(|| {
                args.get(LENGTH_ARGUMENT)
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.heap.root(*value))
            })
            .flatten();
        (offset, requested_length)
    }

    /// The view of an ArrayBuffer `source` that a typed array constructor makes: the validated
    /// offset and length over it.
    pub(super) fn construct_from_buffer(
        &mut self,
        p: &ResidualProgram,
        name: &str,
        kind: TypedArrayKind,
        source_root: RootId,
        offset: Option<RootId>,
        requested_length: Option<RootId>,
        prototype_root: RootId,
    ) -> Result<Value, JsError> {
        let width = kind.width();
        let offset = self.buffer_view_offset(p, name, width, offset)?;
        let requested_length = self.buffer_view_requested_length(p, requested_length)?;
        let source = self.heap.root_value(source_root).unwrap();
        let (buffer_length, resizable) = self.buffer_source_state(p, name, source)?;
        let length = view_length(width, offset, buffer_length, requested_length, resizable)
            .map_err(|reason| self.range_error(p, format!("{name} {reason}")))?;
        Ok(self.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(self.heap.root_value(prototype_root).unwrap()),
                offset,
            }),
            buffer: source,
            length: crate::heap::ViewLength::new(length, resizable && requested_length.is_none()),
        }))
    }

    /// The element count the constructor's `length` argument requests, as an index; `None` when
    /// the argument is absent.
    fn buffer_view_requested_length(
        &mut self,
        p: &ResidualProgram,
        requested_length: Option<RootId>,
    ) -> Result<Option<usize>, JsError> {
        match requested_length {
            Some(root) => {
                let value = self.heap.root_value(root).unwrap();
                Ok(Some(self.array_buffer_to_index(p, value)?))
            }
            None => Ok(None),
        }
    }

    /// The byte length of the ArrayBuffer `source` and whether it is resizable; a detached buffer
    /// is a type error.
    fn buffer_source_state(
        &mut self,
        p: &ResidualProgram,
        name: &str,
        source: Value,
    ) -> Result<(usize, bool), JsError> {
        let Some(Cell::ArrayBuffer {
            bytes,
            detached,
            resizable,
            ..
        }) = self.heap.get(source)
        else {
            unreachable!("typed array buffer source remains live")
        };
        let (buffer_length, resizable, detached) = (bytes.len(), *resizable, *detached);
        if detached {
            return Err(self.type_error(p, format!("{name} backing buffer is detached")));
        }
        Ok((buffer_length, resizable))
    }

    /// The validated byte offset of a typed array over a buffer: a whole number of elements.
    fn buffer_view_offset(
        &mut self,
        p: &ResidualProgram,
        name: &str,
        width: usize,
        offset: Option<RootId>,
    ) -> Result<usize, JsError> {
        let offset_value = offset
            .and_then(|root| self.heap.root_value(root))
            .unwrap_or_else(|| Value::number(0.0));
        let offset = self.buffer_to_index(
            p,
            offset_value,
            super::array_buffer::BufferIndexUse::TypedArrayByteOffset,
        )?;
        aligned_offset(width, offset)
            .map_err(|reason| self.range_error(p, format!("{name} {reason}")))
    }
}

/// Alignment is checked before converting the length argument.
pub(crate) fn aligned_offset(width: usize, offset: usize) -> Result<usize, &'static str> {
    offset
        .is_multiple_of(width)
        .then_some(offset)
        .ok_or("byte offset is out of range")
}

/// Validate the span after conversions and a fresh read of the backing.
pub(crate) fn view_length(
    width: usize,
    offset: usize,
    buffer_length: usize,
    requested_length: Option<usize>,
    resizable: bool,
) -> Result<usize, &'static str> {
    let remaining = buffer_length
        .checked_sub(offset)
        .ok_or("byte offset is out of range")?;
    if requested_length.is_none() && !resizable && !remaining.is_multiple_of(width) {
        return Err("byte length is not divisible by element size");
    }
    let capacity = remaining / width;
    let length = requested_length.unwrap_or(capacity);
    (length <= capacity)
        .then_some(length)
        .ok_or("length is out of range")
}
