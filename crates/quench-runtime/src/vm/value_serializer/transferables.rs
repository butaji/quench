//! value serializer: transferables.

use super::*;

impl Vm {
    pub(crate) fn embedding_mark_untransferable(&mut self, source: RootId) -> Result<(), JsError> {
        let source = self.embedding_value(source)?;
        if let Some(object) = self.object_data_mut(source) {
            object.forbid_structured_transfer();
        }
        Ok(())
    }

    pub(crate) fn embedding_is_marked_untransferable(
        &self,
        source: RootId,
    ) -> Result<bool, JsError> {
        let source = self.embedding_value(source)?;
        Ok(self
            .object_data(source)
            .is_some_and(Object::is_structured_transfer_forbidden))
    }

    pub(crate) fn embedding_mark_uncloneable(&mut self, source: RootId) -> Result<(), JsError> {
        let source = self.embedding_value(source)?;
        // The host marker applies to ordinary objects. Built-in serialized
        // types (arrays, buffers, maps) retain their own clone protocol.
        if self.core.heap.object_record(source).is_some() {
            self.core
                .heap
                .object_mut(source)
                .expect("ordinary object remains live")
                .set_structured_serialization(crate::heap::StructuredSerialization::Forbidden);
        }
        Ok(())
    }

    /// Mark a host object serializable only by transfer (a MessagePort).
    pub(crate) fn embedding_require_transfer(&mut self, source: RootId) -> Result<(), JsError> {
        let source = self.embedding_value(source)?;
        if let Some(object) = self.core.heap.object_mut(source) {
            object.set_structured_serialization(
                crate::heap::StructuredSerialization::TransferRequired,
            );
        }
        Ok(())
    }

    pub(crate) fn embedding_structured_clone_with_transfers(
        &mut self,
        source: RootId,
        transfers: &[RootId],
    ) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        let serialized = self.embedding_serialize(source, transfers, &[])?;
        self.deserialize_message(&program, serialized, &[])
    }

    pub(crate) fn is_array_buffer(&self, value: Value) -> bool {
        matches!(self.core.heap.get(value), Some(Cell::ArrayBuffer { .. }))
    }

    pub(crate) fn is_unshared_array_buffer(&self, value: Value) -> bool {
        matches!(
            self.core.heap.get(value),
            Some(Cell::ArrayBuffer { shared: false, .. })
        )
    }

    /// `ValueSerializer::TransferArrayBuffer`.
    pub(crate) fn wire_transfer_array_buffer(
        &mut self,
        serializer: &mut ValueSerializer,
        id: u32,
        buffer: Value,
    ) {
        serializer.roots.push(self.core.heap.root(buffer));
        serializer.transfers.insert(buffer, id);
    }

    /// `ValueDeserializer::TransferArrayBuffer`.
    pub(crate) fn wire_receive_array_buffer(
        &mut self,
        deserializer: &mut ValueDeserializer,
        id: u32,
        buffer: Value,
    ) {
        let root = self.core.heap.root(buffer);
        deserializer.roots.push(root);
        deserializer.transfers.insert(id, root);
    }

    pub(super) fn uncloneable_with<D: WriteHooks + ?Sized>(
        &mut self,
        program: &ResidualProgram,
        hooks: &mut D,
        value: Value,
    ) -> JsError {
        let message = format!("{} could not be cloned.", self.clone_description(value));
        hooks.data_clone_error(self, program, &message)
    }

    pub(in crate::vm) fn new_array_buffer_cell(
        &mut self,
        bytes: crate::heap::BufferBytes,
        shared: bool,
        max_byte_length: usize,
        resizable: bool,
        immutable: bool,
    ) -> Value {
        let native = if shared {
            Native::SharedArrayBuffer
        } else {
            Native::ArrayBuffer
        };
        let prototype = self.intrinsic_builtin_prototype(native);
        self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(prototype)),
            bytes,
            shared,
            detached: false,
            max_byte_length,
            resizable,
            immutable,
        })
    }

    pub(super) fn structured_clone_transfers(
        &mut self,
        program: &ResidualProgram,
        options: Option<RootId>,
        roots: &mut Vec<RootId>,
    ) -> Result<Vec<RootId>, JsError> {
        let Some(options) = options else {
            return Ok(Vec::new());
        };
        let options = self.embedding_value(options)?;
        if options.is_null() || options.is_undefined() {
            return Ok(Vec::new());
        }
        if !self.is_object_like(options) {
            return Err(
                self.type_error(program, "structuredClone options must be an object".into())
            );
        }
        let transfer_atom = self.intern_atom("transfer");
        let transfer = self.get_property(program, options, transfer_atom)?;
        if transfer.is_null() || transfer.is_undefined() {
            return Ok(Vec::new());
        }
        if !self.is_object_like(transfer) {
            return Err(self.type_error(
                program,
                "structuredClone transfer must be an iterable object".into(),
            ));
        }
        let transfer_root = self.core.heap.root(transfer);
        roots.push(transfer_root);
        let transfer = self.core.heap.root_value(transfer_root).unwrap();
        let transfer_roots = self.iterable_to_rooted_list(program, transfer)?;
        roots.extend(transfer_roots.iter().copied());
        Ok(transfer_roots)
    }

    pub(super) fn validate_transfer_roots(
        &mut self,
        program: &ResidualProgram,
        transfers: &[RootId],
    ) -> Result<(), JsError> {
        let mut seen = HashSet::new();
        for root in transfers.iter().copied() {
            let value = self.core.heap.root_value(root).unwrap();
            if self
                .object_data(value)
                .is_some_and(Object::is_structured_transfer_forbidden)
                || matches!(self.core.heap.get(value), Some(Cell::ArrayBuffer { detached, immutable, bytes, .. })
                    if *detached || *immutable || bytes.is_wasm_view())
            {
                return Err(
                    self.data_clone_error(program, "Cannot transfer object of unsupported type.")
                );
            }
            let valid = matches!(
                self.core.heap.get(value),
                Some(Cell::ArrayBuffer { bytes, shared: false, detached: false, immutable: false, .. }) if !bytes.is_wasm_view()
            );
            if !valid {
                return Err(self.data_clone_error(program, "Found invalid value in transferList."));
            }
            if !seen.insert(value) {
                return Err(
                    self.data_clone_error(program, "Transfer list contains duplicate ArrayBuffer")
                );
            }
        }
        Ok(())
    }
}
