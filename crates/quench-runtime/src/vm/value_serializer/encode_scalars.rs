//! value serializer: encode scalars.

use super::*;

impl Vm {
    /// Serialize `source` as a message, transferring `transfers` (ArrayBuffers) and
    /// writing each of `host_objects` as its index for the receiving host to recreate.
    pub(crate) fn embedding_serialize(
        &mut self,
        source: RootId,
        transfers: &[RootId],
        host_objects: &[RootId],
    ) -> Result<SerializedValue, JsError> {
        let program = self.embedding_program()?;
        self.validate_transfer_roots(&program, transfers)?;
        let mut serializer = ValueSerializer::new(WireOutput::default());
        serializer.write_header();
        for (index, transfer) in transfers.iter().enumerate() {
            let buffer = self.heap.root_value(*transfer).unwrap();
            serializer.transfers.insert(buffer, index as u32);
        }
        let mut hooks = MessageHooks {
            host_objects: host_objects
                .iter()
                .map(|root| self.embedding_value(*root))
                .collect::<Result<_, _>>()?,
            shared: Vec::new(),
        };
        let value = self.embedding_value(source)?;
        let written = self.wire_write(&program, &mut serializer, &mut hooks, value);
        self.release_wire_roots(&mut serializer.roots);
        written?;
        // Node serializes first, then transfers the current backing stores.
        // Getters may resize/detach a buffer, or install a detach key meanwhile.
        let mut transferred = Vec::with_capacity(transfers.len());
        for transfer in transfers {
            let buffer = self.heap.root_value(*transfer).unwrap();
            let (bytes, max_byte_length, resizable) = match self.heap.get(buffer) {
                Some(Cell::ArrayBuffer { detached: true, .. }) => (Default::default(), 0, false),
                Some(Cell::ArrayBuffer { bytes, max_byte_length, resizable, .. }) => {
                    (bytes.clone(), *max_byte_length, *resizable)
                }
                _ => unreachable!("validated transfer remains an ArrayBuffer"),
            };
            // Detaching drops the source's handle, so the bytes move without a copy.
            self.detach_array_buffer_native(&program, &[buffer])?;
            let bytes: crate::heap::BufferBytes = bytes;
            transferred.push(TransferredBuffer { bytes: bytes.into_vec(), max_byte_length, resizable });
        }
        let bytes = std::mem::take(&mut *serializer.output.borrow_mut());
        Ok(SerializedValue { bytes, transferred, shared: hooks.shared })
    }

    pub(crate) fn release_wire_serializer(&mut self, serializer: &mut ValueSerializer) {
        serializer.ids.clear();
        serializer.transfers.clear();
        self.release_wire_roots(&mut serializer.roots);
    }

    /// `WriteObject`.
    pub(crate) fn wire_write<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        serializer: &mut ValueSerializer,
        hooks: &mut D,
        value: Value,
    ) -> Result<(), JsError> {
        let output = serializer.output.clone();
        if value.is_undefined() {
            put_tag(&output, tag::UNDEFINED);
            return Ok(());
        }
        if value.is_null() {
            put_tag(&output, tag::NULL);
            return Ok(());
        }
        if let Some(boolean) = value.as_bool() {
            put_tag(&output, if boolean { tag::TRUE } else { tag::FALSE });
            return Ok(());
        }
        if let Some(number) = value.as_number() {
            put_number(&output, number);
            return Ok(());
        }
        if let Some(text) = self.heap.string(value) {
            put_string(&output, text.units());
            return Ok(());
        }
        match self.heap.get(value) {
            Some(Cell::BigInt(value)) => {
                put_tag(&output, tag::BIGINT);
                put_bigint_contents(&output, &value.to_num());
                Ok(())
            }
            Some(Cell::TypedArray { buffer, .. } | Cell::DataView { buffer, .. }) => {
                // A view's buffer serializes before the view is numbered.
                let buffer = *buffer;
                if !serializer.ids.contains_key(&value) && !serializer.views_as_host_objects {
                    let root = self.heap.root(value);
                    let written = self.wire_receiver(program, serializer, hooks, buffer);
                    self.heap.release_root(root);
                    written?;
                }
                self.wire_receiver(program, serializer, hooks, value)
            }
            _ if self.is_object_like(value) => self.wire_receiver(program, serializer, hooks, value),
            _ => Err(self.uncloneable_with(program, hooks, value)),
        }
    }

    pub(super) fn wire_primitive_wrapper<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        output: &WireOutput,
        hooks: &mut D,
        wrapper: Value,
        inner: Value,
    ) -> Result<(), JsError> {
        if let Some(boolean) = inner.as_bool() {
            put_tag(output, if boolean { tag::TRUE_OBJECT } else { tag::FALSE_OBJECT });
        } else if let Some(number) = inner.as_number() {
            put_tag(output, tag::NUMBER_OBJECT);
            put_double(output, number);
        } else {
            match self.heap.get(inner) {
                Some(Cell::BigInt(value)) => {
                    put_tag(output, tag::BIGINT_OBJECT);
                    put_bigint_contents(output, &value.to_num());
                }
                _ if let Some(text) = self.heap.string(inner) => {
                    put_tag(output, tag::STRING_OBJECT);
                    put_string(output, text.units());
                }
                _ => return Err(self.uncloneable_with(program, hooks, wrapper)),
            }
        }
        Ok(())
    }
}
