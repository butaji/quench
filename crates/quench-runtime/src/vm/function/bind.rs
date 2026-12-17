//! Creation of bound functions (`Function.prototype.bind`): the target's metadata read first,
//! then the bound function object made over the target and the bound values.

use super::*;
use quench_edge::ShapeId;

/// SetFunctionLength's value for a bound function of a target whose `length` is
/// `target_length`, past `bound_count` bound values: 0 for a non-number.
fn bound_length(target_length: Value, bound_count: f64) -> f64 {
    match target_length.as_number() {
        None => 0.0,
        Some(target_length) if target_length.is_infinite() => target_length.max(0.0),
        Some(target_length) => (target_length.trunc() - bound_count).max(0.0),
    }
}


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
        let env = self.native_environment(&[parts.target, parts.this, parts.bound_args]);
        match self.shape.bound_function {
            Some(shape) => Ok(self.bound_function_with_shape(parts, shape, env)),
            None => self.bound_function_defining_shape(parts, env),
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
        let target_root = self.heap.root(target);
        let metadata =
            self.bound_function_metadata(p, target_root, args.len().saturating_sub(1) as f64);
        let target = self
            .heap
            .root_value(target_root)
            .expect("bound target root remains live");
        self.heap.release_root(target_root);
        let (prototype, length, name) = metadata?;
        let this = args.first().copied().unwrap_or(Value::UNDEFINED);
        let bound_args = match args {
            [] | [_] => Value::UNDEFINED,
            [_, values @ ..] => self.heap.alloc_array_of(self.proto.array, values),
        };
        // `name` is "bound " and the target's name, interned as a builtin's name is.
        let name_atom = self.intern_atom(&format!("bound {name}"));
        let name = self.heap.alloc_string(self.atom_value(name_atom));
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

    /// Finish the public function directly in the layout recorded by the first bind.
    fn bound_function_with_shape(
        &mut self,
        parts: BoundFunctionParts,
        shape: ShapeId,
        env: Value,
    ) -> Value {
        let realm = self.realm.globals;
        let object = self.finished_closure_object(
            parts.prototype,
            shape,
            [Value::number(parts.length), parts.name],
            None,
        );
        let function = self.alloc_function_in(
            FunctionRecord::new(object, FunctionKind::Native(Native::FunctionBoundCall), env),
            realm,
        );
        self.capture_function_name_for_atom(function, parts.name_atom);
        function
    }

    /// Record the shape of the public properties for subsequent binds.
    fn bound_function_defining_shape(
        &mut self,
        parts: BoundFunctionParts,
        env: Value,
    ) -> Result<Value, JsError> {
        let function = self.native_in(Native::FunctionBoundCall, env, Some(self.realm.globals));
        self.heap
            .object_mutation(function)
            .expect("bound function has object storage")
            .set_prototype(parts.prototype);
        let length_atom = self.atom.length;
        self.set_property_with_attributes(
            function,
            length_atom,
            Value::number(parts.length),
            PropertyAttributes::READ_ONLY,
        )?;
        self.set_property_with_attributes(
            function,
            self.atom.runtime.name,
            parts.name,
            PropertyAttributes::READ_ONLY,
        )?;
        self.capture_function_name_for_atom(function, parts.name_atom);
        self.shape.bound_function = self
            .object_data(function)
            .map(crate::heap::Object::shape)
            .filter(|&shape| !self.shape_is_dictionary(shape));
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
        let prototype_root = self.heap.root(prototype);
        let outcome = self.bound_function_length_and_name(p, target_root, bound_count);
        self.heap.release_root(prototype_root);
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
        if let Some(length) = self.plain_own_data(target, self.atom.length)
            && let Some(name) = self.plain_own_data(target, self.atom.runtime.name)
        {
            return Ok((
                bound_length(length, bound_count),
                self.heap
                    .string(name)
                    .map(|string| string.to_string())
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
        let length_atom = self.atom.length;
        let length_key = self.heap.alloc_string(self.atom_value(length_atom));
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
        let name_atom = self.atom.runtime.name;
        let target_name = self.get_property(p, target, name_atom)?;
        Ok(self
            .heap
            .string(target_name)
            .map(|string| string.to_string())
            .unwrap_or_default())
    }
}
