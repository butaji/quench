//! Array modern builtins: array from.

use super::*;

impl Vm {
    pub(super) fn array_of_native(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        // The plain body (`plain_array_of`) first: this realm's `Array` constructs a plain array of
        // `args` with no guest code.
        if let Some(array) = self.plain_array_of(constructor, args) {
            return Ok(array);
        }
        let target = if self.is_constructable(constructor) {
            self.construct_value(p, constructor, &[Value::number(args.len() as f64)])?
        } else {
            self.array_create(p, args.len())?
        };
        let root = self.core.heap.root(target);
        let outcome = (|| {
            for (index, value) in args.iter().copied().enumerate() {
                let target = self.core.heap.root_value(root).unwrap();
                self.create_data_property_or_throw(p, target, index, value)?;
            }
            let target = self.core.heap.root_value(root).unwrap();
            self.set_array_like_length(p, target, args.len())?;
            Ok(target)
        })();
        self.core.heap.release_root(root);
        outcome
    }

    pub(super) fn typed_array_of_native(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_constructable(constructor) {
            return Err(self.type_error(p, "typed array of receiver is not a constructor".into()));
        }
        let target = self.array_from_target(
            p,
            constructor,
            Some(args.len()),
            ArrayFromTarget::TypedArray,
        )?;
        let target_root = self.core.heap.root(target);
        let outcome = (|| {
            for (index, value) in args.iter().copied().enumerate() {
                self.typed_array_set(p, target, index, value)?;
            }
            Ok(self.core.heap.root_value(target_root).unwrap())
        })();
        self.core.heap.release_root(target_root);
        outcome
    }

    pub(super) fn array_from_target(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        length: Option<usize>,
        target: ArrayFromTarget,
    ) -> Result<Value, JsError> {
        if self.is_constructable(constructor) {
            let args = length
                .map(|length| vec![Value::number(length as f64)])
                .unwrap_or_default();
            let result = self.construct_value(p, constructor, &args)?;
            if target == ArrayFromTarget::TypedArray && self.typed_array_kind(result).is_none() {
                return Err(
                    self.type_error(p, "typed array constructor returned invalid result".into())
                );
            }
            if target == ArrayFromTarget::TypedArray {
                self.validate_typed_array_result(p, result, length.unwrap_or_default(), true)?;
            }
            Ok(result)
        } else if target == ArrayFromTarget::TypedArray {
            Err(self.type_error(p, "typed array from receiver is not a constructor".into()))
        } else {
            self.array_create(p, length.unwrap_or(0))
        }
    }

    pub(super) fn array_from_native(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        args: &[Value],
        target_kind: ArrayFromTarget,
    ) -> Result<Value, JsError> {
        if target_kind == ArrayFromTarget::TypedArray && !self.is_constructable(constructor) {
            return Err(self.type_error(p, "typed array from receiver is not a constructor".into()));
        }
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let mapfn = args.get(1).copied().filter(|value| !value.is_undefined());
        if mapfn.is_some_and(|mapfn| !self.is_function(mapfn)) {
            return Err(self.type_error(p, "Array.from map function is not callable".into()));
        }
        let map_this = args
            .get(MAP_THIS_ARGUMENT)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        if let Some(array) = self.intact_array_from(constructor, source, mapfn, target_kind) {
            return Ok(array);
        }
        let iterator_symbol = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Iterator);
        let iterator_method = iterator_symbol
            .map(|symbol| self.get_index(p, source, symbol))
            .transpose()?
            .unwrap_or(Value::UNDEFINED);
        if !iterator_method.is_undefined() && !iterator_method.is_null() {
            return self.array_from_iterable(
                p,
                constructor,
                source,
                iterator_method,
                mapfn,
                map_this,
                target_kind,
            );
        }
        self.array_from_array_like(p, constructor, source, mapfn, map_this, target_kind)
    }

    /// `Array.from(source)` on the intrinsic Array of a source whose iteration runs no guest code
    /// (`intact_iteration_kind`): its `@@iterator` Get reads a data property and the construction
    /// calls nothing, so the array of its values is the whole result.
    fn intact_array_from(
        &mut self,
        constructor: Value,
        source: Value,
        mapfn: Option<Value>,
        target_kind: ArrayFromTarget,
    ) -> Option<Value> {
        if mapfn.is_some()
            || target_kind != ArrayFromTarget::Array
            || !self.is_current_realm_native(constructor, Native::Array)
        {
            return None;
        }
        let values = self.intact_iteration_values(source)?;
        Some(self.literal_array(values.len(), |index| values[index]))
    }

    /// `Array.from` of a source with an iterator method: a typed array collects the values
    /// first, and an array fills its target from the iterator's steps.
    fn array_from_iterable(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        source: Value,
        iterator_method: Value,
        mapfn: Option<Value>,
        map_this: Value,
        target_kind: ArrayFromTarget,
    ) -> Result<Value, JsError> {
        if !self.is_function(iterator_method) {
            return Err(self.type_error(p, "iterator method is not callable".into()));
        }
        if target_kind == ArrayFromTarget::TypedArray {
            return self.typed_array_from_iterable(
                p,
                constructor,
                source,
                iterator_method,
                mapfn,
                map_this,
            );
        }
        // Constructing the intrinsic Array (or no constructor) runs no guest code, so the
        // source still iterates as `iterator_method` found it; filling an empty dense array
        // with intact iteration values is then the protocol without its objects.
        let intrinsic_target = !self.is_constructable(constructor)
            || self.is_current_realm_native(constructor, Native::Array);
        let target = self.array_from_target(p, constructor, None, target_kind)?;
        if self.fill_intact_iterable(target, source, mapfn, intrinsic_target) {
            return Ok(target);
        }
        let root = self.core.heap.root(target);
        let outcome =
            self.array_from_iterator_fill(p, root, source, iterator_method, mapfn, map_this);
        self.core.heap.release_root(root);
        outcome
    }

    /// Fills the empty dense `target` with the values of an intact `source` when the target is
    /// the intrinsic Array and the iteration runs no guest code; `false` leaves the protocol to
    /// run.
    fn fill_intact_iterable(
        &mut self,
        target: Value,
        source: Value,
        mapfn: Option<Value>,
        intrinsic_target: bool,
    ) -> bool {
        if mapfn.is_some() || !intrinsic_target || self.dense_array_length(target) != Some(0) {
            return false;
        }
        let Some(values) = self.intact_iteration_values(source) else {
            return false;
        };
        self.append_literal_elements(target, &values)
    }

    /// The iterator protocol of `Array.from`: the method called on `source`, then each step's
    /// value stored at its index of the array rooted at `root`.
    fn array_from_iterator_fill(
        &mut self,
        p: &ResidualProgram,
        root: crate::heap::RootId,
        source: Value,
        iterator_method: Value,
        mapfn: Option<Value>,
        map_this: Value,
    ) -> Result<Value, JsError> {
        let iterator = self.call_value(p, iterator_method, source, &[])?;
        if !self.is_object_like(iterator) {
            return Err(self.type_error(p, "iterator method did not return an object".into()));
        }
        let iterator_root = self.core.heap.root(iterator);
        let mut next_root = None;
        let outcome = self.array_from_iterator_steps(
            p,
            root,
            iterator,
            iterator_root,
            &mut next_root,
            mapfn,
            map_this,
        );
        for root in [Some(iterator_root), next_root].into_iter().flatten() {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The steps of `Array.from`'s iteration of `iterator`, whose `next` is read once and rooted
    /// in `next_root`. Each step's value (through `mapfn` where given) is stored at its index,
    /// and the array's length is set to the count of steps.
    fn array_from_iterator_steps(
        &mut self,
        p: &ResidualProgram,
        root: crate::heap::RootId,
        iterator: Value,
        iterator_root: crate::heap::RootId,
        next_root: &mut Option<crate::heap::RootId>,
        mapfn: Option<Value>,
        map_this: Value,
    ) -> Result<Value, JsError> {
        // GetIteratorFromMethod reads `next` once; every step calls that method.
        let next = self.get_property(p, iterator, self.atom_state.runtime_atoms.next)?;
        let next = *next_root.insert(self.core.heap.root(next));
        let mut index = 0;
        loop {
            let iterator = self.core.heap.root_value(iterator_root).unwrap_or(iterator);
            let Some(mut value) = self.rooted_iterator_step_value(p, iterator_root, next)? else {
                break;
            };
            if let Some(mapfn) = mapfn {
                value = self
                    .call_value(p, mapfn, map_this, &[value, Value::number(index as f64)])
                    .map_err(|error| self.iterator_abrupt(p, iterator, error))?;
            }
            let target = self.core.heap.root_value(root).unwrap();
            if let Err(error) = self.create_data_property_or_throw(p, target, index, value) {
                return Err(self.iterator_abrupt(p, iterator, error));
            }
            index += 1;
        }
        let target = self.core.heap.root_value(root).unwrap();
        self.set_array_like_length(p, target, index)
            .map(|()| target)
    }

    /// `Array.from` of an array-like source: its length is read once, the target is made with
    /// it, and each element is read and stored.
    fn array_from_array_like(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        source: Value,
        mapfn: Option<Value>,
        map_this: Value,
        target_kind: ArrayFromTarget,
    ) -> Result<Value, JsError> {
        let length = self.array_like_length(p, source)?;
        let target = self.array_from_target(p, constructor, Some(length), target_kind)?;
        let root = self.core.heap.root(target);
        let outcome =
            self.array_from_array_like_fill(p, root, source, length, mapfn, map_this, target_kind);
        self.core.heap.release_root(root);
        outcome
    }

    /// The element loop of `array_from_array_like`, which stores each element (through `mapfn`
    /// where given) into the target rooted at `root`.
    fn array_from_array_like_fill(
        &mut self,
        p: &ResidualProgram,
        root: crate::heap::RootId,
        source: Value,
        length: usize,
        mapfn: Option<Value>,
        map_this: Value,
        target_kind: ArrayFromTarget,
    ) -> Result<Value, JsError> {
        for index in 0..length {
            let mut value = self.get_index(p, source, Value::number(index as f64))?;
            if let Some(mapfn) = mapfn {
                let key = Value::number(index as f64);
                value = self.call_value(p, mapfn, map_this, &[value, key])?;
            }
            let target = self.core.heap.root_value(root).unwrap();
            self.array_from_store(p, target, index, value, target_kind)?;
        }
        let target = self.core.heap.root_value(root).unwrap();
        if target_kind == ArrayFromTarget::Array {
            self.set_array_like_length(p, target, length)?;
        }
        Ok(target)
    }

    /// Stores `value` at `index` of the array or typed array `target` that `Array.from` made.
    fn array_from_store(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        index: usize,
        value: Value,
        target_kind: ArrayFromTarget,
    ) -> Result<(), JsError> {
        if target_kind == ArrayFromTarget::TypedArray {
            self.typed_array_set(p, target, index, value)?;
        } else {
            self.create_data_property_or_throw(p, target, index, value)?;
        }
        Ok(())
    }

    pub(super) fn typed_array_from_iterable(
        &mut self,
        p: &ResidualProgram,
        constructor: Value,
        source: Value,
        iterator_method: Value,
        mapfn: Option<Value>,
        map_this: Value,
    ) -> Result<Value, JsError> {
        let constructor = self.core.heap.root(constructor);
        let mapfn = mapfn.map(|value| self.core.heap.root(value));
        let map_this = mapfn.map(|_| self.core.heap.root(map_this));
        let mut values = Vec::new();
        let mut target = None;
        let outcome = (|| {
            values = self.rooted_iterator_list(p, source, iterator_method)?;
            let constructor = self.core.heap.root_value(constructor).unwrap();
            let result = self.array_from_target(
                p,
                constructor,
                Some(values.len()),
                ArrayFromTarget::TypedArray,
            )?;
            let target_root = self.core.heap.root(result);
            target = Some(target_root);
            self.typed_array_store_mapped(p, target_root, &values, mapfn, map_this)?;
            Ok(self.core.heap.root_value(target_root).unwrap())
        })();
        for root in [Some(constructor), mapfn, map_this, target]
            .into_iter()
            .flatten()
        {
            self.core.heap.release_root(root);
        }
        for value in values {
            self.core.heap.release_root(value);
        }
        outcome
    }

    /// Stores the rooted `values` into the typed array rooted at `target_root`, each through the
    /// rooted `mapfn` (with its index and the rooted `map_this`) where one is given.
    fn typed_array_store_mapped(
        &mut self,
        p: &ResidualProgram,
        target_root: crate::heap::RootId,
        values: &[crate::heap::RootId],
        mapfn: Option<crate::heap::RootId>,
        map_this: Option<crate::heap::RootId>,
    ) -> Result<(), JsError> {
        for (index, value) in values.iter().enumerate() {
            let value = self.core.heap.root_value(*value).unwrap();
            let value = if let Some(mapfn) = mapfn {
                let mapfn = self.core.heap.root_value(mapfn).unwrap();
                let map_this = self.core.heap.root_value(map_this.unwrap()).unwrap();
                self.call_value(p, mapfn, map_this, &[value, Value::number(index as f64)])?
            } else {
                value
            };
            let target = self.core.heap.root_value(target_root).unwrap();
            self.typed_array_set(p, target, index, value)?;
        }
        Ok(())
    }
}
