//! ShadowRealm: wrapped functions.

use super::*;

impl Vm {
    pub(super) fn call_shadow_wrapped_function(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let (target, caller, target_realm) = self.shadow_wrapper_slots();
        if args
            .iter()
            .any(|value| self.is_object_like(*value) && !self.is_function(*value))
        {
            return self.with_realm_type_error(
                p,
                caller,
                "ShadowRealm wrapped function argument must be primitive or callable",
            );
        }
        let mut wrapped_args = Vec::with_capacity(args.len());
        for argument in args.iter().copied() {
            wrapped_args.push(if self.is_function(argument) {
                self.wrap_shadow_callable(p, argument, target_realm)?
            } else {
                argument
            });
        }
        let result = match self.call_value(p, target, Value::UNDEFINED, &wrapped_args) {
            Ok(result) => result,
            Err(_) => {
                return self.with_realm_type_error(
                    p,
                    caller,
                    "ShadowRealm wrapped function threw an exception",
                );
            }
        };
        self.cross_shadow_value(
            p,
            result,
            caller,
            "ShadowRealm wrapped function must return a primitive",
        )
    }

    /// The target, caller and target realm that the wrapper's native env records.
    fn shadow_wrapper_slots(&mut self) -> (Value, Value, Value) {
        let env = self.active_native_env().unwrap_or(Value::NULL);
        let target_atom = self.intern_atom("\0quench:shadow-target");
        let caller_atom = self.intern_atom("\0quench:shadow-caller");
        let target_realm_atom = self.intern_atom("\0quench:shadow-target-realm");
        let target = self
            .own_property(env, target_atom)
            .unwrap_or(Value::UNDEFINED);
        let caller = self
            .own_property(env, caller_atom)
            .unwrap_or(self.realm.globals);
        let target_realm = self
            .own_property(env, target_realm_atom)
            .unwrap_or(self.realm.globals);
        (target, caller, target_realm)
    }

    /// A value crossing into `caller`'s realm: a callable is wrapped, a primitive passes, and any
    /// other object is a TypeError with `message`.
    pub(super) fn cross_shadow_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        caller: Value,
        message: &str,
    ) -> Result<Value, JsError> {
        if self.is_function(value) {
            return self.wrap_shadow_callable(p, value, caller);
        }
        if self.is_object_like(value) {
            return self.with_realm_type_error(p, caller, message);
        }
        Ok(value)
    }

    pub(super) fn wrap_shadow_callable(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        caller: Value,
    ) -> Result<Value, JsError> {
        let target_root = self.heap.root(target);
        let name_atom = self.intern_atom("name");
        let (target_realm, name, length) = match self.shadow_callable_metadata(p, target, name_atom)
        {
            Ok(metadata) => metadata,
            Err(_) => {
                self.heap.release_root(target_root);
                return self.with_realm_type_error(
                    p,
                    caller,
                    "ShadowRealm wrapped function metadata failed",
                );
            }
        };
        let wrapper = self.shadow_wrapper_object(p, target, target_root, caller, target_realm)?;
        let length_atom = self.length_atom;
        self.set_function_metadata_value(wrapper, name_atom, name)?;
        self.set_function_metadata_value(wrapper, length_atom, length)?;
        self.heap.release_root(target_root);
        Ok(wrapper)
    }

    /// The realm, `name` and `length` that a wrapper of `target` takes from it.
    fn shadow_callable_metadata(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        name_atom: Atom,
    ) -> Result<(Value, Value, Value), JsError> {
        let target_realm = self.function_realm(p, target)?;
        let length = self.shadow_callable_length(p, target)?;
        let name = self.shadow_callable_name(p, target, name_atom)?;
        Ok((target_realm, name, length))
    }

    /// The `length` a wrapper of `target` takes: its own `length` when it has one, else 0.
    fn shadow_callable_length(
        &mut self,
        p: &ResidualProgram,
        target: Value,
    ) -> Result<Value, JsError> {
        let length_key = self.heap.alloc_string(JsString::from_str("length"));
        let length_descriptor =
            self.object_get_own_property_descriptor(p, &[target, length_key])?;
        if length_descriptor.is_undefined() {
            return Ok(Value::number(0.0));
        }
        let length_atom = self.length_atom;
        let target_length = self.get_property(p, target, length_atom)?;
        Ok(match target_length.as_number() {
            Some(length) if length == f64::INFINITY => target_length,
            Some(length) if length.is_finite() => Value::number(length.trunc().max(0.0)),
            _ => Value::number(0.0),
        })
    }

    /// The `name` a wrapper of `target` takes: its own string `name`, else the empty string.
    fn shadow_callable_name(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        name_atom: Atom,
    ) -> Result<Value, JsError> {
        let name = self.get_property(p, target, name_atom)?;
        Ok(if self.heap.is_string(name) {
            name
        } else {
            self.heap.alloc_string(JsString::from_str(""))
        })
    }

    /// The wrapper object of `target` in `caller`'s realm, its native env recording the target,
    /// the caller and the target realm, and its prototype `Function.prototype`.
    fn shadow_wrapper_object(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        target_root: crate::heap::RootId,
        caller: Value,
        target_realm: Value,
    ) -> Result<Value, JsError> {
        let env = self.object();
        let target_atom = self.intern_atom("\0quench:shadow-target");
        let caller_atom = self.intern_atom("\0quench:shadow-caller");
        let target_realm_atom = self.intern_atom("\0quench:shadow-target-realm");
        self.set_property(
            env,
            target_atom,
            self.heap.root_value(target_root).unwrap_or(target),
        )?;
        self.set_property(env, caller_atom, caller)?;
        self.set_property(env, target_realm_atom, target_realm)?;
        let wrapper = self.native_with_realm(Native::ShadowRealmWrappedFunction, env, caller);
        let function_atom = self.intern_atom("Function");
        let constructor = self.get_property(p, caller, function_atom)?;
        let prototype_atom = self.prototype_atom();
        let function_prototype = self.get_property(p, constructor, prototype_atom)?;
        if let Some(object) = self.object_data_mut(wrapper) {
            object.set_proto(function_prototype);
        }
        Ok(wrapper)
    }

    pub(super) fn set_function_metadata_value(
        &mut self,
        function: Value,
        atom: Atom,
        value: Value,
    ) -> Result<(), JsError> {
        let key = PropertyKey::string(atom);
        self.set_property_attributes(
            function,
            key,
            PropertyAttributes {
                writable: true,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        self.set_property(function, atom, value)?;
        self.set_property_attributes(
            function,
            key,
            PropertyAttributes {
                writable: false,
                enumerable: false,
                configurable: true,
                accessor: false,
                getter: None,
                setter: None,
            },
        );
        Ok(())
    }

    pub(super) fn with_realm_type_error(
        &mut self,
        p: &ResidualProgram,
        realm: Value,
        message: &str,
    ) -> Result<Value, JsError> {
        let prior = self.switch_realm_global(realm);
        let error = self.realm_error_value(p, realm, "TypeError", message);
        self.switch_realm_global(prior);
        Err(error)
    }

    pub(super) fn with_realm_syntax_error(
        &mut self,
        p: &ResidualProgram,
        realm: Value,
        message: String,
    ) -> Result<Value, JsError> {
        let prior = self.switch_realm_global(realm);
        let result = self.realm_error_value(p, realm, "SyntaxError", &message);
        self.switch_realm_global(prior);
        Err(result)
    }

    pub(super) fn realm_error_value(
        &mut self,
        p: &ResidualProgram,
        realm: Value,
        name: &str,
        message: &str,
    ) -> JsError {
        let constructor_atom = self.intern_atom(name);
        let constructor = self.get_property(p, realm, constructor_atom);
        let message_value = self.heap.alloc_string(JsString::from_str(message));
        let error = match constructor {
            Ok(constructor) if self.is_constructable(constructor) => self
                .construct_value_with_new_target(p, constructor, constructor, &[message_value])
                .map(|value| JsError::thrown(value, format!("{name}: {message}"))),
            _ => Err(self.type_error(p, message.into())),
        };
        error.unwrap_or_else(|error| error)
    }
}
