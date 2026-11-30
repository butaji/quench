//! error objects: error constructors.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_error_intrinsics(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let error_prototype = self.object();
        for (index, &(name, native)) in ERROR_CONSTRUCTORS.iter().enumerate() {
            let prototype = if index == 0 {
                error_prototype
            } else {
                self.heap
                    .alloc_object(Self::empty_object(error_prototype))
            };
            self.install_error_class(program, native, name, prototype)?;
        }
        self.set_builtin_named(program, error_prototype, "toString", Native::ErrorToString)?;
        let error_constructor = self.native_value(Native::Error);
        self.install_error_stack_api(program, error_constructor)?;
        self.set_builtin_named(program, error_constructor, "isError", Native::ErrorIsError)?;
        let realm_constructor = self.native_value(Native::RealmTypeError);
        let realm_prototype = self
            .heap
            .alloc_object(Self::empty_object(error_prototype));
        self.set_named(program, realm_constructor, "prototype", realm_prototype)?;
        self.set_named(program, realm_prototype, "constructor", realm_constructor)?;
        let realm_name = self
            .heap
            .alloc_string(JsString::from_str("TypeError"));
        self.set_named(program, realm_prototype, "name", realm_name)?;
        Ok(())
    }

    /// Installs error constructor `native` named `name` with `prototype` as its intrinsic
    /// prototype; every class but `Error` itself inherits from the `Error` constructor.
    pub(in crate::vm) fn install_error_class(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        name: &str,
        prototype: Value,
    ) -> Result<(), JsError> {
        let constructor = self.native_value(native);
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, native), prototype);
        self.set_named_constant(program, constructor, "prototype", prototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_function_name(constructor, name)?;
        let name_value = self.heap.alloc_string(JsString::from_str(name));
        self.set_builtin_value_named(prototype, "name", name_value)?;
        let empty_message = self.heap.alloc_string(JsString::from_str(""));
        self.set_builtin_value_named(prototype, "message", empty_message)?;
        if native != Native::Error {
            let error_constructor = self.native_value(Native::Error);
            if let Some(function) = self.object_data_mut(constructor) {
                function.set_proto(error_constructor);
            }
        }
        Ok(())
    }

    pub(in crate::vm) fn construct_error_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let prototype = self.intrinsic_builtin_prototype(native);
        self.construct_error_with_prototype(program, native, args, prototype, None)
    }

    pub(in crate::vm) fn construct_error_with_new_target(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(new_target).chain(args.iter().copied()),
            |vm| {
                let prototype = vm
                    .native_constructor_prototype(program, new_target, native)?
                    .ok_or_else(|| {
                        JsError::validation("error constructor has no intrinsic prototype".into())
                    })?;
                let stack_target = vm.error_constructor_stack_target(native, new_target);
                vm.construct_error_with_prototype(program, native, args, prototype, stack_target)
            },
        )
    }

    // V8 ErrorUtils::Construct selects SKIP_UNTIL_SEEN only for a plain
    // JSFunction newTarget. Callable proxies and bound functions are distinct
    // callable forms. Our intrinsic constructor has no JS activation to find.
    pub(super) fn error_constructor_stack_target(&self, native: Native, new_target: Value) -> Option<Value> {
        match self.heap.function(new_target) {
            Some(record @ FunctionRecord { kind: FunctionKind::Native(target), .. })
                if *target == native && self.record_realm(record) == self.realm.globals => None,
            Some(FunctionRecord { kind, .. })
                if !matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)) => Some(new_target),
            _ => None,
        }
    }

    pub(super) fn construct_error_with_prototype(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
        prototype: Value,
        stack_target: Option<Value>,
    ) -> Result<Value, JsError> {
        let stack_target = stack_target.map(|target| self.heap.root(target));
        let (message, options, suppressed) = match native {
            Native::SuppressedError => (
                args.get(SUPPRESSED_MESSAGE_ARGUMENT)
                    .copied()
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.heap.root(value)),
                None,
                Some([
                    self.heap
                        .root(args.first().copied().unwrap_or(Value::UNDEFINED)),
                    self.heap
                        .root(args.get(1).copied().unwrap_or(Value::UNDEFINED)),
                ]),
            ),
            _ => (
                args.first()
                    .copied()
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.heap.root(value)),
                args.get(ERROR_OPTIONS_ARGUMENT)
                    .copied()
                    .filter(|value| self.is_object_like(*value))
                    .map(|value| self.heap.root(value)),
                None,
            ),
        };
        let object = self.heap.alloc_object(Object::error(prototype));
        let root = self.heap.root(object);
        let outcome = (|| {
            // Reserve the native stack accessor before message/cause fields,
            // then capture after their observable conversions have completed.
            self.define_error_stack_property(program, self.heap.root_value(root).unwrap())?;
            if let Some(message) = message {
                let value = self.heap.root_value(message).unwrap();
                let message = self.coerce_js_string(program, value)?;
                let message = self.heap.alloc_string(message);
                let object = self.heap.root_value(root).unwrap();
                self.set_builtin_value_named(object, "message", message)?;
            }
            if let Some([error, suppressed]) = suppressed {
                for (name, value) in [("error", error), ("suppressed", suppressed)] {
                    let value = self.heap.root_value(value).unwrap();
                    let object = self.heap.root_value(root).unwrap();
                    self.set_builtin_value_named(object, name, value)?;
                }
            }
            if let Some(options) = options {
                self.install_error_cause(program, root, options)?;
            }
            let object = self.heap.root_value(root).unwrap();
            let stack_target = stack_target
                .and_then(|root| self.heap.root_value(root))
                .unwrap_or(Value::UNDEFINED);
            self.capture_constructed_error_stack(object, stack_target);
            Ok(self.heap.root_value(root).unwrap())
        })();
        for root in [Some(root), message, options, stack_target]
            .into_iter()
            .flatten()
            .chain(suppressed.into_iter().flatten())
        {
            self.heap.release_root(root);
        }
        outcome
    }

    pub(super) fn install_error_cause(
        &mut self,
        program: &ResidualProgram,
        object: RootId,
        options: RootId,
    ) -> Result<(), JsError> {
        let cause_atom = self.intern_atom("cause");
        let cause_key = self.heap.alloc_string("cause".into());
        let value = self.heap.root_value(options).unwrap();
        if self.has_property(program, value, cause_key)? {
            let options = self.heap.root_value(options).unwrap();
            let cause = self.get_property(program, options, cause_atom)?;
            let object = self.heap.root_value(object).unwrap();
            self.set_builtin_value_named(object, "cause", cause)?;
        }
        Ok(())
    }

    pub(in crate::vm) fn construct_aggregate_error(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let input = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let message = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.heap.root(value));
        let options = args
            .get(2)
            .copied()
            .filter(|value| self.is_object_like(*value))
            .map(|value| self.heap.root(value));
        let new_target = self.heap.root(new_target);
        let mut object = None;
        let mut errors_list = Vec::new();
        let outcome = (|| {
            let target = self.heap.root_value(new_target).unwrap();
            let prototype = self
                .native_constructor_prototype(program, target, Native::AggregateError)?
                .ok_or_else(|| {
                    JsError::validation("AggregateError has no intrinsic prototype".into())
                })?;
            let value = self.heap.alloc_object(Object::error(prototype));
            let root = self.heap.root(value);
            object = Some(root);
            self.define_error_stack_property(program, value)?;
            if let Some(message) = message {
                let message = self.heap.root_value(message).unwrap();
                let message = self.coerce_js_string(program, message)?;
                let message = self.heap.alloc_string(message);
                let value = self.heap.root_value(root).unwrap();
                self.set_builtin_value_named(value, "message", message)?;
            }
            if let Some(options) = options {
                self.install_error_cause(program, root, options)?;
            }
            let value = self.heap.root_value(root).unwrap();
            let target = self.heap.root_value(new_target).unwrap();
            let stack_target = self
                .error_constructor_stack_target(Native::AggregateError, target)
                .unwrap_or(Value::UNDEFINED);
            self.capture_constructed_error_stack(value, stack_target);
            let input = self.heap.root_value(input).unwrap();
            errors_list = self.iterable_to_rooted_list(program, input)?;
            let prototype = self.array_prototype_for_realm(self.realm.globals);
            let errors = errors_list
                .iter()
                .map(|value| self.heap.root_value(*value).unwrap())
                .collect();
            let errors = self.new_array_with_prototype(errors, prototype);
            let value = self.heap.root_value(root).unwrap();
            self.set_builtin_value_named(value, "errors", errors)?;
            Ok(value)
        })();
        for root in [Some(input), message, options, Some(new_target), object]
            .into_iter()
            .flatten()
        {
            self.heap.release_root(root);
        }
        for value in errors_list {
            self.heap.release_root(value);
        }
        outcome
    }
}
