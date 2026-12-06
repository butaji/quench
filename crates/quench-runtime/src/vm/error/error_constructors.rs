//! error objects: error constructors.

use super::*;

/// The argument of `AggregateError` that holds its options.
const AGGREGATE_OPTIONS_ARGUMENT: usize = 2;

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
                self.core
                    .heap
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
            .core
            .heap
            .alloc_object(Self::empty_object(error_prototype));
        self.set_named(program, realm_constructor, "prototype", realm_prototype)?;
        self.set_named(program, realm_prototype, "constructor", realm_constructor)?;
        let realm_name = self.core.heap.alloc_string(JsString::from_str("TypeError"));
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
        self.core
            .realm
            .intrinsics
            .builtin_prototypes
            .insert((self.core.realm.globals, native), prototype);
        self.set_named_constant(program, constructor, "prototype", prototype)?;
        self.set_builtin_value_named(prototype, "constructor", constructor)?;
        self.set_builtin_function_name(constructor, name)?;
        let name_value = self.core.heap.alloc_string(JsString::from_str(name));
        self.set_builtin_value_named(prototype, "name", name_value)?;
        let empty_message = self.core.heap.alloc_string(JsString::from_str(""));
        self.set_builtin_value_named(prototype, "message", empty_message)?;
        if native != Native::Error {
            let error_constructor = self.native_value(Native::Error);
            if let Some(function) = self.object_data_mut(constructor) {
                function.set_proto(error_constructor);
            }
        }
        Ok(())
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn construct_error_native(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let prototype = self.intrinsic_builtin_prototype(native);
        self.construct_error_with_prototype(program, native, args, prototype, None)
    }

    #[quench_macros::test_visible]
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
    pub(super) fn error_constructor_stack_target(
        &self,
        native: Native,
        new_target: Value,
    ) -> Option<Value> {
        match self.core.heap.function(new_target) {
            Some(
                record @ FunctionRecord {
                    kind: FunctionKind::Native(target),
                    ..
                },
            ) if *target == native && self.record_realm(record) == self.core.realm.globals => None,
            Some(FunctionRecord { kind, .. })
                if !matches!(kind, FunctionKind::Native(Native::FunctionBoundCall)) =>
            {
                Some(new_target)
            }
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
        let stack_target = stack_target.map(|target| self.core.heap.root(target));
        let (message, options, suppressed) = self.error_constructor_arguments(native, args);
        let object = self.core.heap.alloc_object(Object::error(prototype));
        let root = self.core.heap.root(object);
        let outcome = self.populate_constructed_error(
            program,
            root,
            (message, options, suppressed),
            stack_target,
        );
        for root in [Some(root), message, options, stack_target]
            .into_iter()
            .flatten()
            .chain(suppressed.into_iter().flatten())
        {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The message, options and (for `SuppressedError`) suppressed pair a constructor reads from
    /// its arguments, each rooted.
    fn error_constructor_arguments(
        &mut self,
        native: Native,
        args: &[Value],
    ) -> (Option<RootId>, Option<RootId>, Option<[RootId; 2]>) {
        match native {
            Native::SuppressedError => (
                args.get(SUPPRESSED_MESSAGE_ARGUMENT)
                    .copied()
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.core.heap.root(value)),
                None,
                Some([
                    self.core
                        .heap
                        .root(args.first().copied().unwrap_or(Value::UNDEFINED)),
                    self.core
                        .heap
                        .root(args.get(1).copied().unwrap_or(Value::UNDEFINED)),
                ]),
            ),
            _ => (
                args.first()
                    .copied()
                    .filter(|value| !value.is_undefined())
                    .map(|value| self.core.heap.root(value)),
                args.get(ERROR_OPTIONS_ARGUMENT)
                    .copied()
                    .filter(|value| self.is_object_like(*value))
                    .map(|value| self.core.heap.root(value)),
                None,
            ),
        }
    }

    /// Sets the message, suppressed pair and cause of the error object `root` and captures its
    /// stack, in the order the constructor observes them.
    fn populate_constructed_error(
        &mut self,
        program: &ResidualProgram,
        root: RootId,
        (message, options, suppressed): (Option<RootId>, Option<RootId>, Option<[RootId; 2]>),
        stack_target: Option<RootId>,
    ) -> Result<Value, JsError> {
        (|| {
            // Reserve the native stack accessor before message/cause fields,
            // then capture after their observable conversions have completed.
            self.define_error_stack_property(program, self.core.heap.root_value(root).unwrap())?;
            if let Some(message) = message {
                let value = self.core.heap.root_value(message).unwrap();
                let message = self.coerce_js_string(program, value)?;
                let message = self.core.heap.alloc_string(message);
                let object = self.core.heap.root_value(root).unwrap();
                self.set_builtin_value_named(object, "message", message)?;
            }
            if let Some([error, suppressed]) = suppressed {
                for (name, value) in [("error", error), ("suppressed", suppressed)] {
                    let value = self.core.heap.root_value(value).unwrap();
                    let object = self.core.heap.root_value(root).unwrap();
                    self.set_builtin_value_named(object, name, value)?;
                }
            }
            if let Some(options) = options {
                self.install_error_cause(program, root, options)?;
            }
            let object = self.core.heap.root_value(root).unwrap();
            let stack_target = stack_target
                .and_then(|root| self.core.heap.root_value(root))
                .unwrap_or(Value::UNDEFINED);
            self.capture_constructed_error_stack(object, stack_target);
            Ok(self.core.heap.root_value(root).unwrap())
        })()
    }

    pub(super) fn install_error_cause(
        &mut self,
        program: &ResidualProgram,
        object: RootId,
        options: RootId,
    ) -> Result<(), JsError> {
        let cause_atom = self.intern_atom("cause");
        let cause_key = self.core.heap.alloc_string("cause".into());
        let value = self.core.heap.root_value(options).unwrap();
        if self.has_property(program, value, cause_key)? {
            let options = self.core.heap.root_value(options).unwrap();
            let cause = self.get_property(program, options, cause_atom)?;
            let object = self.core.heap.root_value(object).unwrap();
            self.set_builtin_value_named(object, "cause", cause)?;
        }
        Ok(())
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn construct_aggregate_error(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let (input, message, options, new_target) = self.root_aggregate_arguments(args, new_target);
        let mut roots = AggregateRoots::default();
        let outcome =
            self.build_aggregate_error(program, input, message, options, new_target, &mut roots);
        self.release_aggregate_roots(input, message, options, new_target, roots);
        outcome
    }

    /// Roots the AggregateError arguments: the input iterable, the message and options when
    /// present, and the new target.
    fn root_aggregate_arguments(
        &mut self,
        args: &[Value],
        new_target: Value,
    ) -> (RootId, Option<RootId>, Option<RootId>, RootId) {
        let input = self
            .heap
            .root(args.first().copied().unwrap_or(Value::UNDEFINED));
        let message = args
            .get(1)
            .copied()
            .filter(|value| !value.is_undefined())
            .map(|value| self.core.heap.root(value));
        let options = args
            .get(AGGREGATE_OPTIONS_ARGUMENT)
            .copied()
            .filter(|value| self.is_object_like(*value))
            .map(|value| self.core.heap.root(value));
        (input, message, options, self.core.heap.root(new_target))
    }

    /// Releases the roots of an AggregateError's arguments and of the objects it built.
    fn release_aggregate_roots(
        &mut self,
        input: RootId,
        message: Option<RootId>,
        options: Option<RootId>,
        new_target: RootId,
        roots: AggregateRoots,
    ) {
        for root in [
            Some(input),
            message,
            options,
            Some(new_target),
            roots.object,
        ]
        .into_iter()
        .flatten()
        {
            self.core.heap.release_root(root);
        }
        for value in roots.errors {
            self.core.heap.release_root(value);
        }
    }

    /// Creates the AggregateError object with its message, cause, stack and `errors` array, the
    /// errors being read from the iterable `input`. The roots it makes are recorded in `roots`.
    fn build_aggregate_error(
        &mut self,
        program: &ResidualProgram,
        input: RootId,
        message: Option<RootId>,
        options: Option<RootId>,
        new_target: RootId,
        roots: &mut AggregateRoots,
    ) -> Result<Value, JsError> {
        let target = self.core.heap.root_value(new_target).unwrap();
        let prototype = self
            .native_constructor_prototype(program, target, Native::AggregateError)?
            .ok_or_else(|| {
                JsError::validation("AggregateError has no intrinsic prototype".into())
            })?;
        let value = self.core.heap.alloc_object(Object::error(prototype));
        let root = self.core.heap.root(value);
        roots.object = Some(root);
        self.define_error_stack_property(program, value)?;
        if let Some(message) = message {
            self.set_constructed_error_message(program, root, message)?;
        }
        if let Some(options) = options {
            self.install_error_cause(program, root, options)?;
        }
        self.capture_aggregate_error_stack(root, new_target);
        let input = self.core.heap.root_value(input).unwrap();
        roots.errors = self.iterable_to_rooted_list(program, input)?;
        let errors = self.aggregate_errors_array(&roots.errors);
        let value = self.core.heap.root_value(root).unwrap();
        self.set_builtin_value_named(value, "errors", errors)?;
        Ok(value)
    }

    /// Sets the `message` of the error object `root` to the string conversion of `message`.
    fn set_constructed_error_message(
        &mut self,
        program: &ResidualProgram,
        root: RootId,
        message: RootId,
    ) -> Result<(), JsError> {
        let message = self.core.heap.root_value(message).unwrap();
        let message = self.coerce_js_string(program, message)?;
        let message = self.core.heap.alloc_string(message);
        let value = self.core.heap.root_value(root).unwrap();
        self.set_builtin_value_named(value, "message", message)
    }

    /// Captures the stack of the AggregateError `root`, whose stack skips the frames above
    /// `new_target` as the error constructor does.
    fn capture_aggregate_error_stack(&mut self, root: RootId, new_target: RootId) {
        let value = self.core.heap.root_value(root).unwrap();
        let target = self.core.heap.root_value(new_target).unwrap();
        let stack_target = self
            .error_constructor_stack_target(Native::AggregateError, target)
            .unwrap_or(Value::UNDEFINED);
        self.capture_constructed_error_stack(value, stack_target);
    }

    /// The array an AggregateError's `errors` property holds: the rooted errors, in order.
    fn aggregate_errors_array(&mut self, errors_list: &[RootId]) -> Value {
        let prototype = self.array_prototype_for_realm(self.core.realm.globals);
        let errors = errors_list
            .iter()
            .map(|value| self.core.heap.root_value(*value).unwrap())
            .collect();
        self.new_array_with_prototype(errors, prototype)
    }
}

/// The roots an AggregateError construction makes: the error object once it exists, and the
/// rooted errors read from the iterable. Both are released whatever the outcome.
#[derive(Default)]
struct AggregateRoots {
    object: Option<RootId>,
    errors: Vec<RootId>,
}
