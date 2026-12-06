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
                    .map(|value| self.core.heap.root(*value))
            })
            .flatten();
        let requested_length = buffer_source
            .then(|| {
                args.get(LENGTH_ARGUMENT)
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.core.heap.root(*value))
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
        let source = self.core.heap.root_value(source_root).unwrap();
        let (buffer_length, resizable) = self.buffer_source_state(p, name, source)?;
        let length = self.buffer_view_length(
            p,
            name,
            width,
            offset,
            buffer_length,
            requested_length,
            resizable,
        )?;
        Ok(self.core.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(self.core.heap.root_value(prototype_root).unwrap()),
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
                let value = self.core.heap.root_value(root).unwrap();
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
        }) = self.core.heap.get(source)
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
            .and_then(|root| self.core.heap.root_value(root))
            .unwrap_or_else(|| Value::number(0.0));
        let offset = self.buffer_to_index(
            p,
            offset_value,
            super::array_buffer::BufferIndexUse::TypedArrayByteOffset,
        )?;
        if !offset.is_multiple_of(width) {
            return Err(self.range_error(p, format!("{name} byte offset is out of range")));
        }
        Ok(offset)
    }

    /// The element count of a typed array over a buffer of `buffer_length` bytes at `offset`: the
    /// requested length, or the rest of the buffer, which must fit.
    fn buffer_view_length(
        &mut self,
        p: &ResidualProgram,
        name: &str,
        width: usize,
        offset: usize,
        buffer_length: usize,
        requested_length: Option<usize>,
        resizable: bool,
    ) -> Result<usize, JsError> {
        if offset > buffer_length {
            return Err(self.range_error(p, format!("{name} byte offset is out of range")));
        }
        if requested_length.is_none()
            && !resizable
            && !(buffer_length - offset).is_multiple_of(width)
        {
            return Err(self.range_error(
                p,
                format!("{name} byte length is not divisible by element size"),
            ));
        }
        let length = requested_length.unwrap_or((buffer_length - offset) / width);
        let byte_length = length
            .checked_mul(width)
            .ok_or_else(|| self.range_error(p, format!("{name} length is out of range")))?;
        if offset
            .checked_add(byte_length)
            .is_none_or(|end| end > buffer_length)
        {
            return Err(self.range_error(p, format!("{name} length is out of range")));
        }
        Ok(length)
    }
}
