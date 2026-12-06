//! Creation of bound functions (`Function.prototype.bind`): the target's metadata read first,
//! then the bound function object made over the target and the bound values.

use super::*;

/// SetFunctionLength's value for a bound function of a target whose `length` is
/// `target_length`, past `bound_count` bound values: 0 for a non-number.
fn bound_length(target_length: Value, bound_count: f64) -> f64 {
    match target_length.as_number() {
        None => 0.0,
        Some(target_length) if target_length.is_infinite() => target_length.max(0.0),
        Some(target_length) => (target_length.trunc() - bound_count).max(0.0),
    }
}

/// A bound function's own `length` and `name`: read-only, not enumerable, configurable.
const BOUND_FUNCTION_NAMED_ATTRIBUTES: PropertyAttributes = PropertyAttributes {
    writable: false,
    enumerable: false,
    configurable: true,
    accessor: false,
    getter: None,
    setter: None,
};

/// What `bind_function` reads from the target and the call's arguments before it makes the
/// bound function's object.
struct BoundFunctionParts {
    target: Value,
    this: Value,
    bound_args: Value,
    prototype: Value,
    length: f64,
    name: Value,
    name_atom: Atom,
}

impl Vm {
    pub fn bind_function(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_function(target) {
            return Err(JsError(
                crate::vm::call_printer::NOT_CALLABLE_MESSAGE.into(),
            ));
        }
        let parts = self.read_bound_function_parts(p, target, args)?;
        match self.shape_state.bound_function_shape {
            Some((shape, env_shape)) => {
                Ok(self.bound_function_with_shapes(parts, shape, env_shape))
            }
            None => self.bound_function_defining_shapes(parts),
        }
    }

    /// The target's prototype, `length` and `name` and the bound `this` and arguments, read
    /// before the bound function is made: BoundFunctionCreate's [[GetPrototypeOf]], then
    /// SetFunctionLength's and SetFunctionName's reads of the target, which may run guest code;
    /// the bound function made after them observes nothing they could.
    fn read_bound_function_parts(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        args: &[Value],
    ) -> Result<BoundFunctionParts, JsError> {
        let target_root = self.core.heap.root(target);
        let metadata =
            self.bound_function_metadata(p, target_root, args.len().saturating_sub(1) as f64);
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        self.core.heap.release_root(target_root);
        let (prototype, length, name) = metadata?;
        let this = args.first().copied().unwrap_or(Value::UNDEFINED);
        let bound_args = self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            args.get(1..).unwrap_or_default().to_vec(),
        ));
        // `name` is "bound " and the target's name, interned as a builtin's name is.
        let name_atom = self.intern_atom(&format!("bound {name}"));
        let name = self.core.heap.alloc_string(self.atom_value(name_atom));
        Ok(BoundFunctionParts {
            target,
            this,
            bound_args,
            prototype,
            length,
            name,
            name_atom,
        })
    }

    /// A bound function made over the shapes the first bound function's adds recorded: its
    /// environment's three values and its own `length` and `name` reach those shapes, so the
    /// object is finished there with no shape transition.
    fn bound_function_with_shapes(
        &mut self,
        parts: BoundFunctionParts,
        shape: u32,
        env_shape: u32,
    ) -> Value {
        let (storage, inline) = self.core.heap.initial_object_storage(
            env_shape,
            &[parts.target, parts.this, parts.bound_args],
            false,
        );
        let object_prototype = self.realm_object_prototype(self.core.realm.globals);
        let env = self
            .heap
            .alloc_object(crate::heap::Object::with_property_storage(
                object_prototype,
                storage,
                inline,
            ));
        let realm = self.core.realm.globals;
        let object = self.finished_closure_object(
            parts.prototype,
            shape,
            [Value::number(parts.length), parts.name],
            None,
        );
        let function = self.alloc_function_in(
            FunctionRecord {
                object,
                kind: FunctionKind::Native(Native::FunctionBoundCall),
                env,
            },
            realm,
        );
        self.capture_function_name_for_atom(function, parts.name_atom);
        function
    }

    /// A bound function made with its environment and own properties added one by one, which
    /// records the shapes the next bound functions reuse (`bound_function_with_shapes`).
    fn bound_function_defining_shapes(
        &mut self,
        parts: BoundFunctionParts,
    ) -> Result<Value, JsError> {
        let env = self.object();
        self.set_property(
            env,
            self.atom_state.runtime_atoms.bound_target,
            parts.target,
        )?;
        self.set_property(env, self.atom_state.runtime_atoms.bound_this, parts.this)?;
        self.set_property(
            env,
            self.atom_state.runtime_atoms.bound_args,
            parts.bound_args,
        )?;
        let function = self.native_with_env(Native::FunctionBoundCall, env);
        self.object_data_mut(function)
            .expect("bound function has object storage")
            .set_proto(parts.prototype);
        let length_atom = self.atom_state.length_atom;
        self.set_property_with_attributes(
            function,
            length_atom,
            Value::number(parts.length),
            BOUND_FUNCTION_NAMED_ATTRIBUTES,
        )?;
        self.set_property_with_attributes(
            function,
            self.atom_state.runtime_atoms.name,
            parts.name,
            BOUND_FUNCTION_NAMED_ATTRIBUTES,
        )?;
        self.capture_function_name_for_atom(function, parts.name_atom);
        let shape_of = |vm: &Self, object: Value| {
            vm.object_data(object)
                .map(crate::heap::Object::shape)
                .filter(|&shape| !vm.shape_is_dictionary(shape))
        };
        self.shape_state.bound_function_shape = shape_of(self, function).zip(shape_of(self, env));
        Ok(function)
    }

    /// What a bound function of the target `target_root` holds is read from it (ECMA-262
    /// 10.4.1.3, 20.2.3.2): its prototype, its own `length` less the `bound_count` values
    /// bound (0 for none, or a non-number), and its `name` (empty for a non-string).
    fn bound_function_metadata(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
        bound_count: f64,
    ) -> Result<(Value, f64, String), JsError> {
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        let prototype = self.object_get_prototype_of(p, target)?;
        let prototype_root = self.core.heap.root(prototype);
        let outcome = self.bound_function_length_and_name(p, target_root, bound_count);
        self.core.heap.release_root(prototype_root);
        let (length, name) = outcome?;
        Ok((prototype, length, name))
    }

    fn bound_function_length_and_name(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
        bound_count: f64,
    ) -> Result<(f64, String), JsError> {
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        // A target holding both as own data properties, as a function holds them unless
        // redefined, answers HasOwnProperty and both reads from its shape, running nothing.
        if let Some(length) = self.plain_own_data(target, self.atom_state.length_atom)
            && let Some(name) = self.plain_own_data(target, self.atom_state.runtime_atoms.name)
        {
            return Ok((
                bound_length(length, bound_count),
                self.core
                    .heap
                    .string(name)
                    .map(ToString::to_string)
                    .unwrap_or_default(),
            ));
        }
        let length = self.bound_target_length(p, target_root, bound_count)?;
        let name = self.bound_target_name(p, target_root)?;
        Ok((length, name))
    }

    /// The bound function's `length`: the target's own `length` less the bound values, 0 when
    /// the target has no own `length` (HasOwnProperty, which a Proxy answers through its trap).
    fn bound_target_length(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
        bound_count: f64,
    ) -> Result<f64, JsError> {
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        let length_atom = self.atom_state.length_atom;
        let length_key = self.core.heap.alloc_string(self.atom_value(length_atom));
        let length = if self
            .own_property_enumerable(p, target, length_key)?
            .is_some()
        {
            let target = self
                .heap
                .root_value(target_root)
                .expect("bound target root remains live");
            bound_length(self.get_property(p, target, length_atom)?, bound_count)
        } else {
            0.0
        };
        Ok(length)
    }

    /// The target's `name` as a string, empty for a non-string.
    fn bound_target_name(
        &mut self,
        p: &ResidualProgram,
        target_root: RootId,
    ) -> Result<String, JsError> {
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        let name_atom = self.atom_state.runtime_atoms.name;
        let target_name = self.get_property(p, target, name_atom)?;
        Ok(self
            .heap
            .string(target_name)
            .map(ToString::to_string)
            .unwrap_or_default())
    }
}
