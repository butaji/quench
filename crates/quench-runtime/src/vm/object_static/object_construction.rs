//! Object static builtins: object construction.

use super::*;

impl Vm {
    /// `Object.create(proto)` before its properties argument: an empty ordinary object
    /// inheriting from `proto`, which runs no guest code; `None` when `proto` is neither an
    /// object nor `null`.
    pub fn object_create(&mut self, proto: Value) -> Option<Value> {
        if !proto.is_null() && self.object_data(proto).is_none() && !self.is_wasm_gc_object(proto) {
            return None;
        }
        Some(self.core.heap.alloc_object(Self::empty_object(proto)))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn object_assign(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The plain body answers when every copy is an ordinary data copy; it declines before
        // any guest code could observe a difference, so only the spec slow tail is left below.
        // A fast call that already declined (`declined_fast`) is not tried again.
        if self.job_queue.declined_fast.take() != Some(Native::ObjectAssign)
            && let Some(target) = self.plain_object_assign(args)
        {
            return Ok(target);
        }
        // The arguments and the target stay reachable on the call roots while sources' getters
        // and the target's setters run.
        self.with_call_roots(args.iter().copied(), |vm| {
            let target =
                vm.box_object_or_type_error(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            vm.with_call_roots([target], |vm| {
                for &source in args.iter().skip(1) {
                    vm.copy_enumerable_properties(p, target, source, &[], PropertyCopyKind::Set)?;
                }
                Ok(target)
            })
        })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn object_from_entries(
        &mut self,
        p: &ResidualProgram,
        iterable: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, iterable)?;
        let iterator = self.get_iterator(p, iterable)?;
        let iterator = self.core.heap.root(iterator);
        let mut next_root = None;
        let mut result_root = None;
        let outcome = (|| {
            let receiver = self.core.heap.root_value(iterator).unwrap();
            let next = self.get_property(p, receiver, self.atom_state.runtime_atoms.next)?;
            let next = self.core.heap.root(next);
            next_root = Some(next);
            let result = self.new_from_entries_result();
            let result = self.core.heap.root(result);
            result_root = Some(result);
            loop {
                let Some(entry) = self.rooted_iterator_step_value(p, iterator, next)? else {
                    return Ok(self.core.heap.root_value(result).unwrap());
                };
                self.install_iterated_entry(p, iterator, result, entry)?;
            }
        })();
        for root in [Some(iterator), next_root, result_root]
            .into_iter()
            .flatten()
        {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// Installs the iterated `entry` of `iterator` into the `result` object, then releases the
    /// entry's roots; an abrupt install closes the iterator.
    fn install_iterated_entry(
        &mut self,
        p: &ResidualProgram,
        iterator: crate::heap::RootId,
        result: crate::heap::RootId,
        entry: Value,
    ) -> Result<(), JsError> {
        let entry = self.core.heap.root(entry);
        let mut key_root = None;
        let mut value_root = None;
        let install = self
            .install_from_entry(p, entry, result, &mut key_root, &mut value_root)
            .map_err(|error| {
                self.iterator_abrupt(p, self.core.heap.root_value(iterator).unwrap(), error)
            });
        for root in [Some(entry), key_root, value_root].into_iter().flatten() {
            self.core.heap.release_root(root);
        }
        install
    }

    /// The ordinary object `Object.fromEntries` fills: an empty object of `Object.prototype`
    /// of the current realm.
    fn new_from_entries_result(&mut self) -> Value {
        let prototype = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.core.realm.globals, Native::Object))
            .copied()
            .unwrap_or(self.prototypes.object_proto);
        self.core.heap.alloc_object(Self::empty_object(prototype))
    }

    /// Installs one `[key, value]` entry of `Object.fromEntries` on `result`. `entry` is the
    /// rooted entry; the key and value roots it takes are recorded in `key_root` and
    /// `value_root` so the caller releases them.
    fn install_from_entry(
        &mut self,
        p: &ResidualProgram,
        entry: crate::heap::RootId,
        result: crate::heap::RootId,
        key_root: &mut Option<crate::heap::RootId>,
        value_root: &mut Option<crate::heap::RootId>,
    ) -> Result<(), JsError> {
        let object = self.core.heap.root_value(entry).unwrap();
        if !self.is_object_like(object) {
            return Err(self.type_error(p, "Object.fromEntries entry is not an object".into()));
        }
        let key = self.get_index(p, object, Value::number(0.0))?;
        let key = self.core.heap.root(key);
        *key_root = Some(key);
        let object = self.core.heap.root_value(entry).unwrap();
        let value = self.get_index(p, object, Value::number(1.0))?;
        let value = self.core.heap.root(value);
        *value_root = Some(value);
        let raw_key = self.core.heap.root_value(key).unwrap();
        let property_key = self.to_property_key(p, raw_key)?;
        self.core.heap.update_root(key, property_key);
        let key = if self.core.heap.is_symbol(property_key) {
            PropertyKey::symbol(property_key)
        } else if let Some(atom) = self.string_key_atom(property_key) {
            PropertyKey::string(atom)
        } else {
            unreachable!("ToPropertyKey returns a string or symbol")
        };
        let object = self.core.heap.root_value(result).unwrap();
        let value = self.core.heap.root_value(value).unwrap();
        // The unexposed ordinary result owns only default data properties.
        self.set_shape_property(object, key, value)
    }

    pub fn box_object(&mut self, value: Value) -> Result<Value, JsError> {
        if self.is_object_like(value) {
            return Ok(value);
        }
        if value.is_null() || value.is_undefined() {
            return Err(JsError("cannot convert nullish value to object".into()));
        }
        self.box_primitive_object(value)
    }

    pub(in crate::vm) fn box_object_or_type_error(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, value)?;
        self.box_object(value)
    }
}
