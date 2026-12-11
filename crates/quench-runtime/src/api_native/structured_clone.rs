//! Native context API: structured clone.

use super::*;

impl<'a> NativeContext<'a> {
    /// Structured-clone a rooted value using the active realm's object graph.
    /// Mark an ordinary host object as excluded from structured serialization.
    pub fn mark_uncloneable_rooted(&mut self, value: RootId) -> Result<(), RootedError> {
        self.vm
            .embedding_mark_uncloneable(value)
            .map_err(|error| self.error(error))
    }

    pub fn mark_untransferable_rooted(&mut self, value: RootId) -> Result<(), RootedError> {
        self.vm
            .embedding_mark_untransferable(value)
            .map_err(|error| self.error(error))
    }

    pub fn is_marked_untransferable_rooted(&mut self, value: RootId) -> Result<bool, RootedError> {
        self.vm
            .embedding_is_marked_untransferable(value)
            .map_err(|error| self.error(error))
    }

    /// `ValueSerializer::WriteValue` through an embedder's hooks.
    pub fn serializer_write_value(
        &mut self,
        serializer: &mut crate::ValueSerializer,
        value: RootId,
        delegate: &mut dyn SerializerDelegate,
    ) -> Result<(), RootedError> {
        let result = self.vm.embedding_value(value).and_then(|value| {
            let program = self.vm.embedding_program()?;
            self.vm
                .wire_write(&program, serializer, &mut Scripted(delegate), value)
        });
        result.map_err(|error| self.error(error))
    }

    /// `ValueSerializer::TransferArrayBuffer`; `false` when `buffer` is no ArrayBuffer.
    pub fn serializer_transfer_array_buffer(
        &mut self,
        serializer: &mut crate::ValueSerializer,
        id: u32,
        buffer: RootId,
    ) -> Result<bool, RootedError> {
        let buffer = self
            .vm
            .embedding_value(buffer)
            .map_err(|error| self.error(error))?;
        if !self.vm.is_unshared_array_buffer(buffer) {
            return Ok(false);
        }
        self.vm.wire_transfer_array_buffer(serializer, id, buffer);
        Ok(true)
    }

    /// Release the objects a serializer numbered.
    pub fn serializer_release(&mut self, serializer: &mut crate::ValueSerializer) {
        self.vm.release_wire_serializer(serializer);
    }

    /// `ValueDeserializer::ReadHeader`.
    pub fn deserializer_read_header(
        &mut self,
        deserializer: &mut crate::ValueDeserializer,
    ) -> Result<(), RootedError> {
        let result = self
            .vm
            .embedding_program()
            .and_then(|program| self.vm.wire_read_header(&program, deserializer));
        result.map_err(|error| self.error(error))
    }

    /// `ValueDeserializer::ReadValue` through an embedder's hooks.
    pub fn deserializer_read_value(
        &mut self,
        deserializer: &mut crate::ValueDeserializer,
        delegate: &mut dyn DeserializerDelegate,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_program().and_then(|program| {
            self.vm
                .wire_read_value(&program, deserializer, &mut Scripted(delegate))
        });
        self.completion(result)
    }

    /// `ValueDeserializer::TransferArrayBuffer`; `false` when `buffer` is no
    /// ArrayBuffer or SharedArrayBuffer.
    pub fn deserializer_transfer_array_buffer(
        &mut self,
        deserializer: &mut crate::ValueDeserializer,
        id: u32,
        buffer: RootId,
    ) -> Result<bool, RootedError> {
        let buffer = self
            .vm
            .embedding_value(buffer)
            .map_err(|error| self.error(error))?;
        if !self.vm.is_array_buffer(buffer) {
            return Ok(false);
        }
        self.vm.wire_receive_array_buffer(deserializer, id, buffer);
        Ok(true)
    }

    /// Release the objects a deserializer created or was handed.
    pub fn deserializer_release(&mut self, deserializer: &mut crate::ValueDeserializer) {
        self.vm.release_wire_deserializer(deserializer);
    }

    /// Capture a Send + Sync graph; source transfer detachment occurs once here.
    pub fn capture_owned_clone_rooted(
        &mut self,
        value: RootId,
        transfers: &[RootId],
    ) -> Result<crate::owned_clone::Graph, RootedError> {
        crate::owned_clone::capture(self, value, transfers)
    }

    pub fn import_owned_clone_rooted(
        &mut self,
        graph: &crate::owned_clone::Graph,
    ) -> Result<RootId, RootedError> {
        crate::owned_clone::import(self, graph)
    }

    pub fn clone_metadata_rooted(
        &mut self,
        value: RootId,
    ) -> Result<Option<crate::owned_clone::Metadata>, RootedError> {
        let metadata = self
            .vm
            .embedding_clone_metadata(value)
            .map_err(|e| self.error(e))?;
        Ok(metadata.map(|m| self.scoped_metadata(m)))
    }

    /// `metadata` with the buffer of a view scoped to this context.
    fn scoped_metadata(
        &mut self,
        metadata: crate::owned_clone::Metadata<Value>,
    ) -> crate::owned_clone::Metadata {
        use crate::owned_clone::Metadata as M;
        match metadata {
            M::View {
                kind,
                buffer,
                offset,
                length,
                tracking,
            } => M::View {
                kind,
                buffer: self.scoped_value(buffer),
                offset,
                length,
                tracking,
            },
            M::SharedBuffer(b) => M::SharedBuffer(b),
            M::RegExp(s, f) => M::RegExp(s, f),
            M::Error(s) => M::Error(s),
            M::Buffer {
                bytes,
                shared,
                detached,
                maximum,
                resizable,
            } => M::Buffer {
                bytes,
                shared,
                detached,
                maximum,
                resizable,
            },
        }
    }

    pub fn clone_bigint_rooted(&mut self, text: &str) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_clone_bigint(text);
        self.completion(result)
    }

    pub fn clone_allocate_rooted(
        &mut self,
        node: &crate::owned_clone::Node,
        operands: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_clone_allocate(node, operands);
        self.completion(result)
    }

    pub fn clone_collection_insert_rooted(
        &mut self,
        target: RootId,
        args: &[RootId],
        map: bool,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_clone_collection_insert(target, args, map);
        self.completion(result)
    }

    pub fn structured_clone_rooted(
        &mut self,
        value: RootId,
        options: Option<RootId>,
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_structured_clone(value, options);
        self.completion(result)
    }

    /// Clone with an already-converted transfer sequence. Host Web IDL conversion
    /// owns iteration; the VM must not consult the public iterator a second time.
    /// Mark a host object serializable only when listed for transfer, as a MessagePort.
    pub fn require_transfer_rooted(&mut self, value: RootId) -> Result<(), RootedError> {
        self.vm
            .embedding_require_transfer(value)
            .map_err(|error| self.error(error))
    }

    /// Serialize `value` for another agent: `transfers` (ArrayBuffers) move into the
    /// result, and each of `host_objects` becomes a reference the receiver supplies.
    pub fn serialize_rooted(
        &mut self,
        value: RootId,
        transfers: &[RootId],
        host_objects: &[RootId],
    ) -> Result<crate::SerializedValue, RootedError> {
        self.vm
            .embedding_serialize(value, transfers, host_objects)
            .map_err(|error| self.error(error))
    }

    /// Deserialize into this heap, substituting `host_objects` in the sender's order.
    pub fn deserialize_rooted(
        &mut self,
        serialized: crate::SerializedValue,
        host_objects: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_deserialize(serialized, host_objects);
        self.completion(result)
    }

    pub fn structured_clone_with_transfers_rooted(
        &mut self,
        value: RootId,
        transfers: &[RootId],
    ) -> Result<RootId, RootedError> {
        let result = self
            .vm
            .embedding_structured_clone_with_transfers(value, transfers);
        self.completion(result)
    }
}
