//! Map and Set builtins: weak collections.

use super::collection_construction::KeyedCtor;
use super::*;

impl Vm {
    pub(super) fn keep_alive(&mut self, value: Value) {
        if !self.job.kept_alive.contains_key(&value.to_bits()) {
            let root = self.heap.root(value);
            self.job.kept_alive.insert(value.to_bits(), root);
        }
    }

    #[quench_macros::test_visible]
    pub(crate) fn clear_kept_objects(&mut self) {
        for (_, root) in self.job.kept_alive.drain() {
            self.heap.release_root(root);
        }
    }

    pub(in crate::vm) fn construct_weak_collection_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let ctor = match native {
            Native::WeakMap => KeyedCtor::WeakMap,
            Native::WeakSet => KeyedCtor::WeakSet,
            _ => return Err(JsError("invalid weak collection constructor".into())),
        };
        let prototype = self.prototype_from_new_target(p, new_target, |vm, p, realm| {
            let (name, intrinsic) = if ctor == KeyedCtor::WeakMap {
                ("WeakMap", vm.proto.weak_map)
            } else {
                ("WeakSet", vm.proto.weak_set)
            };
            vm.realm_constructor_prototype(p, realm, name, Some(intrinsic))
        })?;
        let cell = match ctor {
            KeyedCtor::WeakMap => Cell::WeakMap {
                object: Box::new(Self::empty_object(prototype)),
                entries: Box::default(),
            },
            KeyedCtor::WeakSet => Cell::WeakSet {
                object: Box::new(Self::empty_object(prototype)),
                entries: Box::default(),
            },
            KeyedCtor::Map | KeyedCtor::Set => {
                return Err(JsError("invalid weak collection constructor".into()));
            }
        };
        let collection = self.heap.alloc(cell);
        self.initialize_collection_iterable(p, ctor, collection, args)
    }

    pub(in crate::vm) fn construct_weak_ref_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let target = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_weak_key_value(target) {
            return Err(self.type_error(p, "WeakRef target must be an object".into()));
        }
        self.keep_alive(target);
        let target = self
            .heap
            .weak_handle(target)
            .ok_or_else(|| self.type_error(p, "WeakRef target is not a live object".into()))?;
        let prototype = self.prototype_from_new_target(p, new_target, |vm, p, realm| {
            vm.realm_constructor_prototype(p, realm, "WeakRef", None)
        })?;
        Ok(self.heap.alloc(Cell::WeakRef {
            object: Box::new(Self::empty_object(prototype)),
            target: Some(target),
        }))
    }

    pub(super) fn is_weak_key_value(&self, value: Value) -> bool {
        let is_object = self.is_object_like(value);
        let is_unique_symbol = self.heap.is_symbol(value)
            && !self
                .atom
                .symbol_registry
                .values()
                .any(|symbol| *symbol == value);
        is_object || is_unique_symbol
    }

    pub(in crate::vm) fn weak_key(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        if self.is_weak_key_value(value) {
            Ok(value)
        } else {
            Err(self.type_error(p, "weak collection keys must be objects".into()))
        }
    }
}
