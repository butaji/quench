//! Native context API: indexed tables, raw typed-value access, metadata hooks, and primitive prototypes.

use super::*;
use crate::heap::Object;
use crate::vm::{META_HOOK_COUNT, MetaHook};

impl<'a> NativeContext<'a> {
    /// Allocates an indexed table with optional 1-based inline storage.
    pub fn create_indexed_table(&mut self, array_cap: usize, one_based: bool) -> RootId {
        let value = self.vm.hole_array_with_origin(array_cap, one_based);
        self.scoped_value(value)
    }

    /// Allocates a plain prototype-free object without built-in properties.
    pub fn create_bare_object(&mut self) -> RootId {
        let value = self.vm.heap.alloc_object(Object::new(Value::NULL));
        self.scoped_value(value)
    }

    /// Reads an own key directly from `table` without metadata hook or prototype lookup.
    pub fn raw_get(&mut self, table: RootId, key: RootId) -> RootId {
        let result = match (self.vm.root_value(table), self.vm.root_value(key)) {
            (Some(t), Some(k)) => self.vm.raw_get_value(t, k),
            _ => Value::UNDEFINED,
        };
        self.scoped_value(result)
    }

    /// Read guest-visible own data, including pending host properties.
    /// Unlike storage inspection this propagates initializer failures.
    pub fn read_own_value(&mut self, table: RootId, key: RootId) -> Result<RootId, RootedError> {
        let target = self.vm.embedding_value(table).map_err(|error| self.error(error))?;
        let key = self.vm.embedding_value(key).map_err(|error| self.error(error))?;
        let program = self.vm.embedding_program().map_err(|error| self.error(error))?;
        let value = self.vm.read_own_value(&program, target, key).map_err(|error| self.error(error))?;
        Ok(self.scoped_value(value))
    }

    /// Writes or deletes an own key directly on `table` without metadata hook interception.
    pub fn raw_set(
        &mut self,
        table: RootId,
        key: RootId,
        value: RootId,
    ) -> Result<(), RootedError> {
        let t = self
            .vm
            .embedding_value(table)
            .map_err(|error| self.error(error))?;
        let k = self
            .vm
            .embedding_value(key)
            .map_err(|error| self.error(error))?;
        let v = self
            .vm
            .embedding_value(value)
            .map_err(|error| self.error(error))?;
        self.vm
            .raw_set_value(None, t, k, v)
            .map_err(|error| self.error(error))
    }

    /// Computes raw structural sequence border without metadata hook invocation.
    pub fn raw_len(&self, value: RootId) -> i64 {
        self.vm
            .root_value(value)
            .map_or(0, |v| self.vm.raw_sequence_border(v))
    }

    /// Tests value equality directly without invoking `MetaHook::Eq`.
    pub fn raw_equal(&self, left: RootId, right: RootId) -> bool {
        match (self.vm.root_value(left), self.vm.root_value(right)) {
            (Some(l), Some(r)) => self.vm.value_equal(l, r),
            _ => false,
        }
    }

    /// Advances stateless key/value iteration over `table` past `key`.
    pub fn next_entry(
        &mut self,
        table: RootId,
        key: RootId,
    ) -> Result<Option<(RootId, RootId)>, RootedError> {
        let t = self
            .vm
            .embedding_value(table)
            .map_err(|error| self.error(error))?;
        let k = self
            .vm
            .embedding_value(key)
            .map_err(|error| self.error(error))?;
        let next = self
            .vm
            .next_raw_entry(t, k)
            .map_err(|error| self.error(error))?;
        Ok(next.map(|(nk, nv)| (self.scoped_value(nk), self.scoped_value(nv))))
    }

    /// Registers metadata hook property names corresponding to `MetaHook` variants.
    pub fn register_meta_hooks(&mut self, names: [&str; META_HOOK_COUNT]) {
        self.vm.register_meta_hooks(names);
    }

    /// Attaches or clears metadata descriptor `meta` on `target`.
    pub fn set_meta_descriptor(
        &mut self,
        target: RootId,
        meta: RootId,
    ) -> Result<(), RootedError> {
        let t = self
            .vm
            .embedding_value(target)
            .map_err(|error| self.error(error))?;
        let m = self
            .vm
            .embedding_value(meta)
            .map_err(|error| self.error(error))?;
        self.vm
            .set_meta_descriptor(t, m)
            .map_err(|error| self.error(error))
    }

    /// Reads metadata hook `hook` from `target`'s descriptor, without prototype walks or invoking it.
    pub fn meta_hook_rooted(&mut self, target: RootId, hook: MetaHook) -> Option<RootId> {
        let value = self.vm.root_value(target).and_then(|v| self.vm.meta_hook_value(v, hook))?;
        Some(self.scoped_value(value))
    }

    /// Reads metadata descriptor attached to `target`, or its primitive prototype if any.
    pub fn get_meta_descriptor(&mut self, target: RootId) -> RootId {
        let result = self
            .vm
            .root_value(target)
            .and_then(|v| self.vm.get_meta_descriptor(v))
            .unwrap_or(Value::UNDEFINED);
        self.scoped_value(result)
    }

    /// Sets shared prototype/metadata descriptor for string values.
    pub fn set_string_prototype(&mut self, proto: RootId) {
        let value = self
            .vm
            .root_value(proto)
            .filter(|v| !v.is_undefined() && !v.is_null())
            .unwrap_or(Value::NULL);
        self.vm.set_string_prototype(value);
    }

    /// Sets shared prototype/metadata descriptor for numeric values.
    pub fn set_number_prototype(&mut self, proto: RootId) {
        let value = self
            .vm
            .root_value(proto)
            .filter(|v| !v.is_undefined() && !v.is_null())
            .unwrap_or(Value::NULL);
        self.vm.set_number_prototype(value);
    }

    /// Stores multi-return values for the current native invocation and returns the primary result.
    pub fn return_multiple(&mut self, values: &[RootId]) -> Result<RootId, RootedError> {
        let mut resolved = smallvec::SmallVec::<[Value; 8]>::with_capacity(values.len());
        for &root in values {
            let value = self
                .vm
                .embedding_value(root)
                .map_err(|error| self.error(error))?;
            resolved.push(value);
        }
        let first = self.vm.set_return_values(&resolved);
        Ok(self.scoped_value(first))
    }

    /// Takes trailing return values past the primary value from the last multi-return call.
    pub fn take_extra_returns(&mut self) -> Vec<RootId> {
        self.vm
            .take_extra_returns()
            .into_iter()
            .map(|value| self.scoped_value(value))
            .collect()
    }

    /// Takes the first trailing return value past the primary value without allocating a vector.
    pub fn take_first_extra_return(&mut self) -> RootId {
        let value = self.vm.take_first_extra_return();
        self.scoped_value(value)
    }

    /// Returns the total value count produced by the most recent multi-return call or resumption.
    pub fn last_return_count(&self) -> u32 {
        self.vm.last_return_count()
    }

    /// Validates, stores, and instantiates function `0` of `program` as a scoped callable root.
    pub fn instantiate_program(
        &mut self,
        program: crate::bytecode::ResidualProgram,
    ) -> Result<RootId, RootedError> {
        program
            .validate_unless_proven()
            .map_err(|msg| self.error(crate::JsError::validation(msg)))?;
        // Only modules share a root environment. A callable script binds its
        // arguments and locals afresh on every invocation, including reentry.
        let pid = if program.is_module() {
            self.vm.store_module_program(program)
        } else {
            self.vm.store_dynamic_program(program)
        }
        .ok_or_else(|| RootedError::host("program store capacity exceeded"))?;
        let stored = self
            .vm
            .programs
            .get(pid)
            .ok_or_else(|| RootedError::host("missing instantiated program"))?;
        let prev = self.vm.active.program;
        self.vm.set_active_program(pid);
        let result = self.vm.closure(&stored, 0, Value::NULL);
        if self.vm.programs.get(prev).is_some() {
            self.vm.set_active_program(prev);
        }
        self.completion(result)
    }

    /// Returns whether `root` references a live stackful `Coroutine` heap cell.
    pub fn is_coroutine_rooted(&self, root: RootId) -> bool {
        matches!(
            self.vm.root_value(root).and_then(|v| self.vm.heap.get(v)),
            Some(crate::heap::Cell::Coroutine(_))
        )
    }

    /// Returns raw identity bits for a heap-allocated value referenced by `root`.
    pub fn heap_identity_rooted(&self, root: RootId) -> Option<u64> {
        let value = self.vm.root_value(root)?;
        self.vm.heap.get(value).map(|_| value.to_bits())
    }
}
