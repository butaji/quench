//! error objects: error constructors.

use super::*;

/// The first member installs the family's prototype layout in the normal
/// order, including the intermediate headers recorded by snapshots. Remaining
/// members can fill the three slots directly. The proof stays in this loop.
struct ErrorPrototypes {
    parent: Value,
    header: crate::heap::InlineObjectHeader,
}

impl ErrorPrototypes {
    fn allocate(&self, vm: &mut Vm, constructor: Value, name: Atom) -> Value {
        let name = vm.heap.alloc_string(vm.atom_value(name));
        let message = vm.heap.alloc_string(JsString::from_text(""));
        let values = [constructor, name, message];
        vm.heap.alloc_retained_record(self.header, self.parent, &values)
    }
}

/// The argument of `AggregateError` that holds its options.
const AGGREGATE_OPTIONS_ARGUMENT: usize = 2;

impl Vm {
    pub(in crate::vm) fn install_error_intrinsics(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let error_prototype = self.object();
        let (&(name, native), subclasses) = ERROR_CONSTRUCTORS.split_first().expect("Error");
        self.install_error_class(program, native, name, error_prototype)?;
        self.install_error_subclasses(program, error_prototype, subclasses, |_, _, _| Ok(()))?;
        self.set_builtin_named(program, error_prototype, crate::vm::static_atoms::static_atom!("toString"), Native::ErrorToString)?;
        let error_constructor = self.native_value(Native::Error);
        self.install_error_stack_api(program, error_constructor)?;
        self.set_builtin_named(program, error_constructor, crate::vm::static_atoms::static_atom!("isError"), Native::ErrorIsError)?;
        let realm_constructor = self.native_value(Native::RealmTypeError);
        let realm_prototype = self.heap.alloc_object(Self::empty_object(error_prototype));
        self.set_named(program, realm_constructor, crate::vm::static_atoms::static_atom!("prototype"), realm_prototype)?;
        self.set_named(program, realm_prototype, crate::vm::static_atoms::static_atom!("constructor"), realm_constructor)?;
        let realm_name = self.heap.alloc_string(JsString::from_text("TypeError"));
        self.set_named(program, realm_prototype, crate::vm::static_atoms::static_atom!("name"), realm_name)?;
        Ok(())
    }

    /// Derive one family from its first member. The namespace publication
    /// happens in declaration order, after the constructor is fully linked.
    pub(in crate::vm) fn install_error_subclasses(
        &mut self,
        program: &ResidualProgram,
        parent: Value,
        classes: &[(Atom, Native)],
        mut publish: impl FnMut(&mut Vm, Atom, Value) -> Result<(), JsError>,
    ) -> Result<(), JsError> {
        let Some((&(name, native), rest)) = classes.split_first() else {
            return Ok(());
        };
        let first = self.heap.alloc_object(Self::empty_object(parent));
        let constructor = self.install_error_class(program, native, name, first)?;
        let shape = self.object_data(first).expect("fresh error prototype").shape();
        let row = ErrorPrototypes {
            parent,
            header: crate::heap::InlineObjectHeader::of_run(parent, shape),
        };
        publish(self, name, constructor)?;
        for &(name, native) in rest {
            let constructor = self.native_value(native);
            let prototype = row.allocate(self, constructor, name);
            self.link_error_prototype(program, native, prototype, constructor)?;
            self.set_builtin_function_name(constructor, name)?;
            self.inherit_error_constructor(constructor);
            publish(self, name, constructor)?;
        }
        Ok(())
    }

    fn install_error_class(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        name: Atom,
        prototype: Value,
    ) -> Result<Value, JsError> {
        let constructor = self.native_value(native);
        self.link_error_prototype(program, native, prototype, constructor)?;
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("constructor"), constructor)?;
        self.set_builtin_function_name(constructor, name)?;
        let name_value = self.heap.alloc_string(self.atom_value(name));
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("name"), name_value)?;
        let empty_message = self.heap.alloc_string(JsString::from_text(""));
        self.set_builtin_value_named(prototype, crate::vm::static_atoms::static_atom!("message"), empty_message)?;
        if native != Native::Error {
            self.inherit_error_constructor(constructor);
        }
        Ok(constructor)
    }

    fn link_error_prototype(
        &mut self,
        program: &ResidualProgram,
        native: Native,
        prototype: Value,
        constructor: Value,
    ) -> Result<(), JsError> {
        self.realm
            .intrinsics
            .builtin_prototypes
            .insert((self.realm.globals, native), prototype);
        self.set_named_constant(program, constructor, crate::vm::static_atoms::static_atom!("prototype"), prototype)
    }

    fn inherit_error_constructor(&mut self, constructor: Value) {
        let error_constructor = self.native_value(Native::Error);
        if let Some(mut function) = self.heap.object_mutation(constructor) {
            function.set_prototype(error_constructor);
        }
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
        match self.heap.function(new_target) {
            Some(record)
                if record.kind() == FunctionKind::Native(native)
                    && self.record_realm(record) == self.realm.globals =>
            {
                None
            }
            Some(record)
                if record.kind() != FunctionKind::Native(Native::FunctionBoundCall) =>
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
        let stack_target = stack_target.map(|target| self.heap.root(target));
        let (message, options, suppressed) = self.error_constructor_arguments(native, args);
        let object = self.heap.alloc_error_object(prototype);
        let root = self.heap.root(object);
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
            self.heap.release_root(root);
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
            self.define_error_stack_property(program, self.heap.root_value(root).unwrap())?;
            if let Some(message) = message {
                let value = self.heap.root_value(message).unwrap();
                let message = self.coerce_js_string(program, value)?;
                let message = self.heap.alloc_string(message);
                let object = self.heap.root_value(root).unwrap();
                self.set_builtin_value_named(object, crate::vm::static_atoms::static_atom!("message"), message)?;
            }
            if let Some([error, suppressed]) = suppressed {
                for (name, value) in [(crate::vm::static_atoms::static_atom!("error"), error), (crate::vm::static_atoms::static_atom!("suppressed"), suppressed)] {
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
        })()
    }

    pub(super) fn install_error_cause(
        &mut self,
        program: &ResidualProgram,
        object: RootId,
        options: RootId,
    ) -> Result<(), JsError> {
        let cause_atom = crate::vm::static_atoms::static_atom!("cause");
        let cause_key = self.heap.alloc_string("cause".into());
        let value = self.heap.root_value(options).unwrap();
        if self.has_property(program, value, cause_key)? {
            let options = self.heap.root_value(options).unwrap();
            let cause = self.get_property(program, options, cause_atom)?;
            let object = self.heap.root_value(object).unwrap();
            self.set_builtin_value_named(object, crate::vm::static_atoms::static_atom!("cause"), cause)?;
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
            .map(|value| self.heap.root(value));
        let options = args
            .get(AGGREGATE_OPTIONS_ARGUMENT)
            .copied()
            .filter(|value| self.is_object_like(*value))
            .map(|value| self.heap.root(value));
        (input, message, options, self.heap.root(new_target))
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
            self.heap.release_root(root);
        }
        for value in roots.errors {
            self.heap.release_root(value);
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
        let target = self.heap.root_value(new_target).unwrap();
        let prototype = self
            .native_constructor_prototype(program, target, Native::AggregateError)?
            .ok_or_else(|| {
                JsError::validation("AggregateError has no intrinsic prototype".into())
            })?;
        let value = self.heap.alloc_error_object(prototype);
        let root = self.heap.root(value);
        roots.object = Some(root);
        self.define_error_stack_property(program, value)?;
        if let Some(message) = message {
            self.set_constructed_error_message(program, root, message)?;
        }
        if let Some(options) = options {
            self.install_error_cause(program, root, options)?;
        }
        self.capture_aggregate_error_stack(root, new_target);
        let input = self.heap.root_value(input).unwrap();
        roots.errors = self.iterable_to_rooted_list(program, input)?;
        let errors = self.aggregate_errors_array(&roots.errors);
        let value = self.heap.root_value(root).unwrap();
        self.set_builtin_value_named(value, crate::vm::static_atoms::static_atom!("errors"), errors)?;
        Ok(value)
    }

    /// Sets the `message` of the error object `root` to the string conversion of `message`.
    fn set_constructed_error_message(
        &mut self,
        program: &ResidualProgram,
        root: RootId,
        message: RootId,
    ) -> Result<(), JsError> {
        let message = self.heap.root_value(message).unwrap();
        let message = self.coerce_js_string(program, message)?;
        let message = self.heap.alloc_string(message);
        let value = self.heap.root_value(root).unwrap();
        self.set_builtin_value_named(value, crate::vm::static_atoms::static_atom!("message"), message)
    }

    /// Captures the stack of the AggregateError `root`, whose stack skips the frames above
    /// `new_target` as the error constructor does.
    fn capture_aggregate_error_stack(&mut self, root: RootId, new_target: RootId) {
        let value = self.heap.root_value(root).unwrap();
        let target = self.heap.root_value(new_target).unwrap();
        let stack_target = self
            .error_constructor_stack_target(Native::AggregateError, target)
            .unwrap_or(Value::UNDEFINED);
        self.capture_constructed_error_stack(value, stack_target);
    }

    /// The array an AggregateError's `errors` property holds: the rooted errors, in order.
    fn aggregate_errors_array(&mut self, errors_list: &[RootId]) -> Value {
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        let errors = errors_list
            .iter()
            .map(|value| self.heap.root_value(*value).unwrap())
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
