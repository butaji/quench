//! Native context API: buffers and views.

use super::*;

impl<'a> NativeContext<'a> {
    /// The pinned bytes of an ArrayBuffer, typed array or DataView. A fixed buffer keeps
    /// this address for its lifetime, so native code may hold the pointer while the
    /// buffer is reachable; a resizable buffer keeps it only until it resizes.
    pub fn buffer_storage_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<BufferStorage>, RootedError> {
        let result = self.vm.embedding_buffer_storage(root);
        let storage = result.map_err(|error| self.error(error))?;
        Ok(storage.map(|(storage, buffer)| BufferStorage {
            buffer: self.scoped_value(buffer),
            ..storage
        }))
    }

    /// Snapshot collection entries without advancing iterators or invoking hooks.
    pub fn collection_preview_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<CollectionPreview>, RootedError> {
        let result = self.vm.embedding_collection_preview(root);
        let preview = result.map_err(|error| self.error(error))?;
        Ok(preview.map(|preview| CollectionPreview {
            entries: preview
                .entries
                .into_iter()
                .map(|value| self.scoped_value(value))
                .collect(),
            is_key_value: preview.is_key_value,
        }))
    }

    /// Read floating-point view elements through their internal slots.
    pub fn floating_view_values_rooted(
        &mut self,
        root: RootId,
    ) -> Result<Option<Vec<f64>>, RootedError> {
        let result = self.vm.embedding_floating_view_values(root);
        result.map_err(|error| self.error(error))
    }

    /// Copy native bytes into an intrinsic Uint8Array with its own fixed backing.
    /// No guest constructor, iterator, or indexed property hook is invoked.
    /// Compute the real byte offset needed to align an ArrayBuffer's backing
    /// address. Fixed buffers retain their physical address across snapshots
    /// and writes; resizable buffers retain it only until they resize.
    pub fn array_buffer_aligned_offset_rooted(
        &mut self,
        root: RootId,
        alignment: usize,
    ) -> Result<usize, RootedError> {
        self.vm
            .embedding_array_buffer_aligned_offset(root, alignment)
            .map_err(|error| self.error(error))
    }

    pub fn uint8_array_rooted(&mut self, bytes: &[u8]) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_uint8_array(bytes);
        self.completion(result)
    }

    /// A Uint8Array that takes ownership of `bytes` as its backing store.
    pub fn uint8_array_from_rooted(&mut self, bytes: Vec<u8>) -> Result<RootId, RootedError> {
        let result = self.vm.embedding_uint8_array_from(bytes);
        self.completion(result)
    }

    /// Copy the raw bytes from a typed array or DataView without per-index guest property reads.
    pub fn view_bytes_rooted(&self, root: RootId) -> Option<Vec<u8>> {
        self.vm
            .root_value(root)
            .and_then(|value| self.vm.embedding_view_bytes(value))
    }

    /// Run `f` over the bytes of an ArrayBuffer, SharedArrayBuffer, typed array or
    /// DataView in place; `None` for any other value.
    pub fn with_buffer_bytes_rooted<T>(
        &self,
        root: RootId,
        f: impl FnOnce(&[u8]) -> T,
    ) -> Option<T> {
        self.vm
            .root_value(root)
            .and_then(|value| self.vm.embedding_with_buffer_bytes(value, f))
    }

    /// Run `f` over those bytes for writing in place; `None` for any other value or a
    /// detached or immutable buffer.
    pub fn with_buffer_bytes_mut_rooted<T>(
        &mut self,
        root: RootId,
        f: impl FnOnce(&mut [u8]) -> T,
    ) -> Option<T> {
        let value = self.vm.root_value(root)?;
        self.vm.embedding_with_buffer_bytes_mut(value, f)
    }

    /// Run `f` over the bytes a typed array or DataView views, without copying them.
    pub fn with_view_bytes_rooted<T>(&self, root: RootId, f: impl FnOnce(&[u8]) -> T) -> Option<T> {
        self.vm
            .root_value(root)
            .and_then(|value| self.vm.embedding_with_view_bytes(value, f))
    }

    /// Run `f` over the bytes `within` a view and a writable buffer's bytes at once.
    pub fn with_view_and_buffer_bytes_mut_rooted<T>(
        &mut self,
        input: RootId,
        within: std::ops::Range<usize>,
        output: RootId,
        f: impl FnOnce(&[u8], &mut [u8]) -> T,
    ) -> Option<T> {
        let (input, output) = (self.vm.root_value(input)?, self.vm.root_value(output)?);
        self.vm
            .embedding_with_view_and_buffer_bytes_mut(input, within, output, f)
    }

    /// Snapshot at most `maximum` original bytes of an ArrayBuffer or buffer view.
    pub fn bytes_prefix_rooted(&self, root: RootId, maximum: usize) -> Option<Vec<u8>> {
        self.vm
            .root_value(root)
            .and_then(|value| self.vm.embedding_bytes_prefix(value, maximum))
    }
}
