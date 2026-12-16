use super::*;
use crate::{HostExecutionContext, HostFunctionId, NativeContext};

// Native environments have no bytecode-function binding metadata.
const NATIVE_ENVIRONMENT_FUNCTION: u32 = u32::MAX;

#[repr(usize)]
enum HostEnvironmentSlot {
    Operation,
    Data,
    Constructible,
}

impl HostEnvironmentSlot {
    // The first capture occupies Data for single-value API compatibility.
    // Subsequent captures follow the reserved constructor flag.
    fn capture(index: usize) -> usize {
        if index == 0 {
            Self::Data as usize
        } else {
            Self::Constructible as usize + index
        }
    }

    fn count(captures: usize) -> Option<usize> {
        captures.checked_sub(1).map(|last| Self::capture(last) + 1)
    }
}

/// Whether a host callback is a plain function or an ordinary constructor.
#[derive(Clone, Copy)]
pub(crate) enum HostShape {
    Function,
    Constructor,
}

/// Constructors carry at most their one public API data value. Only a
/// callable can own a tuple, whose second capture skips the constructor bit.
#[derive(Clone, Copy)]
enum Binding<'a> {
    Function(&'a [Value]),
    Constructor(Value),
}

/// Arguments a host call roots without allocating their list: all but 12 of the 906 host
/// operations `quench` declares take at most this many.
const HOST_CALL_INLINE_ARGUMENTS: usize = 6;

impl Vm {
    fn host_descriptor(
        &self,
        id: HostFunctionId,
    ) -> Result<crate::HostFunctionDescriptor, JsError> {
        self.host
            .function_descriptor(id.0 as usize)
            .ok_or_else(|| JsError("unknown host function index".into()))
    }

    pub(crate) fn install_host_function(
        &mut self,
        target: Value,
        key: &str,
        id: HostFunctionId,
    ) -> Result<(), JsError> {
        let binding = crate::HostBinding::named(id, key, self.host_descriptor(id)?);
        self.install_binding(target, binding)
    }

    /// Install one resolved member. The property's key can alias the operation.
    fn install_binding(&mut self, target: Value, binding: crate::HostBinding<'_>) -> Result<(), JsError> {
        let function = self.host_callback(
            binding.id(), binding.name, binding.length, Binding::Function(&[]), None,
        );
        let atom = self.intern_atom(binding.key());
        self.set_property_with_attributes(target, atom, function, DEFAULT_PROPERTY_ATTRIBUTES)
    }

    /// A native function's private environment: traced slots outside any scope chain.
    pub(super) fn native_environment(&mut self, slots: &[Value]) -> Value {
        self.native_environment_from(slots.iter().copied())
    }

    /// A native environment of `head`'s slots then `tail`'s, without collecting them first.
    pub(super) fn native_environment_joined(
        &mut self,
        head: &[Value],
        tail: impl ExactSizeIterator<Item = Value>,
    ) -> Value {
        let len = head.len() + tail.len();
        self.native_environment_from(Joined(head.iter().copied().chain(tail), len))
    }

    fn native_environment_from(&mut self, slots: impl ExactSizeIterator<Item = Value>) -> Value {
        let run = self.heap.environment_runs.copy_from_values(slots);
        let scope = crate::heap::EnvironmentScopeRef::shared(None);
        self.heap
            .alloc_environment(
                Value::NULL,
                NATIVE_ENVIRONMENT_FUNCTION,
                run,
                scope,
            )
            .0
    }

    /// One host callback: a plain function or an ordinary constructor, with an optional
    /// JavaScript name override and optional traced private data.
    pub(crate) fn create_host_function(
        &mut self,
        id: HostFunctionId,
        shape: HostShape,
        name: Option<&str>,
        data: Option<Value>,
    ) -> Result<Value, JsError> {
        match (shape, data) {
            (HostShape::Function, None) => {
                self.bind_host_function(id, Binding::Function(&[]), name)
            }
            (HostShape::Function, Some(data)) => {
                self.bind_host_function(id, Binding::Function(&[data]), name)
            }
            (HostShape::Constructor, data) => {
                let data = data.unwrap_or(Value::UNDEFINED);
                self.bind_host_function(id, Binding::Constructor(data), name)
            }
        }
    }

    pub(crate) fn create_host_function_with_captures(
        &mut self,
        id: HostFunctionId,
        data: &[Value],
    ) -> Result<Value, JsError> {
        self.bind_host_function(id, Binding::Function(data), None)
    }

    fn bind_host_function(
        &mut self,
        id: HostFunctionId,
        binding: Binding<'_>,
        name_override: Option<&str>,
    ) -> Result<Value, JsError> {
        self.embedding_program()?;
        let descriptor = self.host_descriptor(id)?;
        let function = self.host_callback(id, descriptor.name, descriptor.length, binding, name_override);
        if matches!(binding, Binding::Constructor(_)) {
            self.install_constructor_prototype(function)?;
        }
        Ok(function)
    }

    fn host_callback(
        &mut self,
        id: HostFunctionId,
        name: &'static str,
        length: u16,
        binding: Binding<'_>,
        name_override: Option<&str>,
    ) -> Value {
        let environment = self.host_function_environment(id, binding);
        if matches!(binding, Binding::Function(_))
            && name_override.is_none()
            && self.execution.host_statics.callback_surface == crate::CallbackSurface::Opaque
        {
            return self.native_in(Native::HostFunction, environment, Some(self.realm.globals));
        }
        self.named_native_function(
            Native::HostFunction,
            environment,
            name_override.unwrap_or(name),
            f64::from(length),
        )
    }

    /// The environment of a host function that runs operation `id`: the operation number alone for a
    /// plain callback, else the traced slots of its operation, data and constructibility.
    fn host_function_environment(
        &mut self,
        id: HostFunctionId,
        binding: Binding<'_>,
    ) -> Value {
        let operation = Value::number(f64::from(id.0));
        match binding {
            Binding::Function([]) => operation,
            Binding::Constructor(data) => self.native_environment(&[operation, data, Value::TRUE]),
            Binding::Function([data]) => self.native_environment(&[operation, *data]),
            Binding::Function(captures) => {
                let count = HostEnvironmentSlot::capture(captures.len() - 1) + 1;
                // Write directly to the traced run. The constructor slot
                // always stays empty, even for a boolean second capture.
                let mut values = captures.iter().copied();
                self.native_environment_from((0..count).map(|slot| {
                    if slot == HostEnvironmentSlot::Operation as usize {
                        operation
                    } else if slot == HostEnvironmentSlot::Constructible as usize {
                        Value::UNDEFINED
                    } else {
                        values.next().expect("one value per capture slot")
                    }
                }))
            }
        }
    }

    /// Validate the erased callback boundary once, before exposing any
    /// captures. The binding site and the callback share the same arity.
    pub(crate) fn host_captures<const N: usize>(
        &self,
        id: HostFunctionId,
    ) -> Result<[Value; N], JsError> {
        let environment = self.active_native_env()
            .ok_or_else(|| JsError("captures require an active native callback".into()))?;
        let count = HostEnvironmentSlot::count(N);
        if self.host_operation_index(environment) != Some(id.0)
            || self.heap.environment_slot_count(environment) != count
        {
            return Err(JsError("wrong host callback or capture count".into()));
        }
        let mut values = [Value::UNDEFINED; N];
        for (index, value) in values.iter_mut().enumerate() {
            *value = self.heap.environment_slot(environment, HostEnvironmentSlot::capture(index))
                .ok_or_else(|| JsError("invalid host capture".into()))?;
        }
        Ok(values)
    }

    /// Gives the constructor `function` its `prototype` object, whose `constructor` is `function`.
    fn install_constructor_prototype(&mut self, function: Value) -> Result<(), JsError> {
        let prototype = self
            .heap
            .alloc_object(Self::empty_object(self.proto.object));
        let constructor_atom = self.atom.runtime.constructor;
        self.set_property_with_attributes(
            prototype,
            constructor_atom,
            function,
            PropertyAttributes {
                enumerable: false,
                ..DEFAULT_PROPERTY_ATTRIBUTES
            },
        )?;
        let prototype_atom = self.prototype_atom();
        self.set_property_with_attributes(
            function,
            prototype_atom,
            prototype,
            PropertyAttributes {
                enumerable: false,
                configurable: false,
                ..DEFAULT_PROPERTY_ATTRIBUTES
            },
        )
    }

    pub(super) fn host_function_constructible(&self, environment: Value) -> bool {
        self.heap
            .environment_slot(environment, HostEnvironmentSlot::Constructible as usize)
            .and_then(Value::as_bool)
            == Some(true)
    }

    pub(crate) fn host_function_data(&self) -> Result<Value, JsError> {
        let environment = self
            .active_native_env()
            .ok_or_else(|| JsError("host data requires an active native callback".into()))?;
        if environment.as_number().is_some() {
            return Ok(Value::UNDEFINED);
        }
        self.heap
            .environment_slot(environment, HostEnvironmentSlot::Data as usize)
            .ok_or_else(|| JsError("invalid host function data environment".into()))
    }

    pub(super) fn promise_job_boundary(
        &mut self,
        resource: Option<HostExecutionContext>,
        before: bool,
    ) -> Result<(), JsError> {
        let Some(resource) = resource else {
            return Ok(());
        };
        if !self.host.observes_promise_job_boundaries() {
            return Ok(());
        }
        let mut context = NativeContext::new(self);
        (context.host_statics().promise_job_boundary)(&mut context, resource, before)
            .map_err(|error| context.finish_error(error))
    }

    pub(super) fn initialize_host(&mut self) -> Result<(), JsError> {
        for global in self.host.global_functions().iter() {
            self.install_binding(self.realm.globals, *global)?;
        }
        let mut context = NativeContext::new(self);
        (context.host_statics().initialize)(&mut context)
            .map_err(|error| context.finish_error(error))
    }

    /// The rest of the host's installation in a restored VM (`Host::resume`).
    pub(super) fn resume_host(&mut self) -> Result<(), JsError> {
        let mut context = NativeContext::new(self);
        (context.host_statics().resume)(&mut context).map_err(|error| context.finish_error(error))
    }

    pub(super) fn initialize_host_shadow_realm(
        &mut self,
        global: crate::RootId,
    ) -> Result<Option<Value>, JsError> {
        let mut context = NativeContext::new(self);
        let callback = (context.host_statics().initialize_shadow_realm)(&mut context, global)
            .map_err(|error| context.finish_error(error))?;
        callback
            .map(|root| {
                context
                    .rooted_value(root)
                    .ok_or_else(|| JsError("Host realm formatter root expired".into()))
            })
            .transpose()
    }

    pub(super) fn call_host_function(
        &mut self,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let result = self.run_host_function(receiver, args);
        // Host operations read strings as text, which they may make on demand.
        self.heap.charge_materialized_text();
        result
    }

    /// The host operation index a host function's `environment` names (`create_host_function`):
    /// the number itself, or its `HostEnvironmentSlot::Operation` slot.
    #[inline]
    pub fn host_operation_index(&self, environment: Value) -> Option<u32> {
        if let Some(index) = environment.as_int() {
            return u32::try_from(index).ok();
        }
        let number = environment.as_number().or_else(|| {
            self.heap
                .environment_slot(environment, HostEnvironmentSlot::Operation as usize)
                .and_then(Value::as_number)
        })?;
        let index = number as u32;
        (f64::from(index) == number).then_some(index)
    }

    /// The host operations the heap's host functions run, ascending, each with the plain
    /// operation its row may forward a call to (`run_host_function`); and, apart, per set of
    /// globals no loaded program names, those only the global object holds for them, which run
    /// only when code reads one of those names (`unnamed_global_functions`).
    pub fn held_host_operations(&self) -> (Vec<u32>, Vec<(Vec<String>, Vec<u32>)>) {
        let unnamed = self.unnamed_global_functions();
        let mut held = Vec::new();
        let mut lazy = vec![Vec::new(); unnamed.len()];
        self.heap
            .for_each_live_function_record(|record_id, function| {
                if function.kind() == FunctionKind::Native(Native::HostFunction) {
                    let only = unnamed.iter().position(|(_, functions)| {
                        functions
                            .iter()
                            .any(|function| function.direct_function_index() == Some(record_id))
                    });
                    only.map_or(&mut held, |only| &mut lazy[only])
                        .push(function.env);
                }
            });
        let held = self.operations_of_environments(held);
        let lazy = unnamed
            .into_iter()
            .zip(lazy)
            .map(|((names, _), environments)| {
                (
                    names,
                    self.operations_of_environments(environments)
                        .into_iter()
                        .filter(|index| held.binary_search(index).is_err())
                        .collect(),
                )
            })
            .collect();
        (held, lazy)
    }

    /// The host operations of the host functions among `environments`, each with its plain
    /// forwarding operation, ascending and without repeats.
    fn operations_of_environments(&self, environments: Vec<Value>) -> Vec<u32> {
        let mut operations = Vec::new();
        for index in environments
            .into_iter()
            .filter_map(|environment| self.host_operation_index(environment))
        {
            operations.push(index);
            if let Some(crate::staged::host_rows::HostRow::PlainText { plain, .. }) =
                self.host.function_row(index as usize)
            {
                operations.push(plain);
            }
        }
        operations.sort_unstable();
        operations.dedup();
        operations
    }

    fn run_host_function(&mut self, receiver: Value, args: &[Value]) -> Result<Value, JsError> {
        let index = self
            .active_native_env()
            .and_then(|environment| self.host_operation_index(environment))
            .ok_or_else(|| JsError("invalid host function environment".into()))?;
        if let Some(value) = self
            .host
            .host_function_intrinsic(index as usize)
            .and_then(|intrinsic| self.host_intrinsic_value(intrinsic, args))
        {
            return Ok(value);
        }
        if let Some(plain) =
            crate::staged::host_rows::concrete_plain(self.host.function_row(index as usize), args)
        {
            // The declared operation answers `false` for a call it leaves to the operation's own steps.
            let written = self.invoke_host_operation(plain, receiver, args)?;
            if written != Value::FALSE {
                return Ok(Value::UNDEFINED);
            }
        }
        self.invoke_host_operation(index, receiver, args)
    }

    /// Runs host operation `index`'s callback for the active host function's call.
    /// The leaf host function `index`'s value over `receiver` and `args` (`host_value_in_place`): its callback in
    /// a native scope of its own, with the bookkeeping `call_native_activated` makes for any native call (the
    /// interrupt check, the step clock, the multi-return reset, the text charge) but no activation: a leaf reads no
    /// frame, realm or callee. `None` where it raises, having changed nothing the activated call does not redo.
    #[inline(never)]
    pub(super) fn leaf_host_value(&mut self, index: usize, receiver: Value, args: &[Value]) -> Option<Value> {
        let callback = self.host.function_callback(index)?;
        if self.check_execution_interrupt().is_err() {
            return None;
        }
        crate::clock::note_step();
        let generation = self.call.return_gen;
        // A leaf reaches no collection safepoint, so its arguments are lent in place
        // (`RootTable::borrow`) rather than rooted, until its result is read.
        let mut arguments = smallvec::SmallVec::<[_; HOST_CALL_INLINE_ARGUMENTS]>::new();
        let borrowed = self.heap.borrow_roots(args, &mut arguments);
        let value = {
            let mut context = NativeContext::with_new_target(self, None);
            let receiver = context.scoped_value(receiver);
            if !borrowed {
                arguments.extend(args.iter().map(|value| context.scoped_value(*value)));
            }
            let result = callback(&mut context, receiver, &arguments);
            context.finish(result).ok()
        };
        if borrowed {
            self.heap.end_borrowed_roots();
        }
        let value = value?;
        if self.call.return_gen == generation && self.call.last_return_count != 1 {
            self.clear_extra_returns_cold();
        }
        self.heap.charge_materialized_text();
        Some(value)
    }

    fn invoke_host_operation(
        &mut self,
        index: u32,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let callback = self
            .host
            .function_callback(index as usize)
            .ok_or_else(|| JsError("unknown host function index".into()))?;
        let callee = self.active_native_callable();
        let new_target = self
            .call
            .construct_target
            .filter(|target| Some(target.callee) == callee)
            .map(|target| target.new_target);
        let mut context = NativeContext::with_new_target(self, new_target);
        let receiver = context.scoped_value(receiver);
        let arguments = args
            .iter()
            .map(|value| context.scoped_value(*value))
            .collect::<smallvec::SmallVec<[_; HOST_CALL_INLINE_ARGUMENTS]>>();
        let result = callback(&mut context, receiver, &arguments);
        context.finish(result)
    }
}

/// An iterator of a known length (`Chain` states none, though both its halves do).
struct Joined<I>(I, usize);

impl<I: Iterator<Item = Value>> Iterator for Joined<I> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let next = self.0.next();
        self.1 -= usize::from(next.is_some());
        next
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.1, Some(self.1))
    }
}

impl<I: Iterator<Item = Value>> ExactSizeIterator for Joined<I> {}
