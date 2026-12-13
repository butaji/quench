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
    const COUNT: usize = Self::Data as usize + 1;
    const CONSTRUCTOR_COUNT: usize = Self::Constructible as usize + 1;
}

/// Arguments a host call roots without allocating their list: all but 12 of the 906 host
/// operations `quench` declares take at most this many.
const HOST_CALL_INLINE_ARGUMENTS: usize = 6;

impl Vm {
    /// A native function's private environment: traced slots outside any scope chain.
    pub(super) fn native_environment(&mut self, slots: &[Value]) -> Value {
        self.heap
            .alloc_environment(
                Value::NULL,
                NATIVE_ENVIRONMENT_FUNCTION,
                crate::heap::EnvironmentSlots::from_values(slots.iter().copied()),
                crate::heap::EnvironmentScopeRef::new(crate::heap::EnvironmentScope {
                    program: None,
                    root_eval_scope: false,
                    binding_site_pc: None,
                    dynamic_bindings: Vec::new().into(),
                    with_objects: Box::default(),
                }),
            )
            .0
    }

    pub(crate) fn create_host_function(&mut self, id: HostFunctionId) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, None, false, None)
    }

    pub(crate) fn create_host_constructor(&mut self, id: HostFunctionId) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, None, true, None)
    }

    pub(crate) fn create_host_constructor_with_data(
        &mut self,
        id: HostFunctionId,
        data: Value,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, Some(data), true, None)
    }

    pub(crate) fn create_host_function_with_data(
        &mut self,
        id: HostFunctionId,
        data: Value,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, Some(data), false, None)
    }

    pub(crate) fn create_named_host_constructor(
        &mut self,
        id: HostFunctionId,
        name: &str,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, None, true, Some(name))
    }

    pub(crate) fn create_named_host_constructor_with_data(
        &mut self,
        id: HostFunctionId,
        name: &str,
        data: Value,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, Some(data), true, Some(name))
    }

    pub(crate) fn create_named_host_function(
        &mut self,
        id: HostFunctionId,
        name: &str,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, None, false, Some(name))
    }

    pub(crate) fn create_named_host_function_with_data(
        &mut self,
        id: HostFunctionId,
        name: &str,
        data: Value,
    ) -> Result<Value, JsError> {
        self.create_host_function_with_capture(id, Some(data), false, Some(name))
    }

    fn create_host_function_with_capture(
        &mut self,
        id: HostFunctionId,
        data: Option<Value>,
        constructible: bool,
        name_override: Option<&str>,
    ) -> Result<Value, JsError> {
        self.embedding_program()?;
        let binding = self
            .host
            .function_descriptor(id.0 as usize)
            .ok_or_else(|| JsError("unknown host function index".into()))?;
        let environment = self.host_function_environment(id, data, constructible);
        let function = self.native_with_env(Native::HostFunction, environment);
        if !constructible
            && name_override.is_none()
            && self.execution.host_statics.callback_surface == crate::CallbackSurface::Opaque
        {
            return Ok(function);
        }
        self.install_host_metadata(
            function,
            name_override.unwrap_or(binding.name),
            binding.length,
        )?;
        if constructible {
            self.install_constructor_prototype(function)?;
        }
        Ok(function)
    }

    fn install_host_metadata(
        &mut self,
        function: Value,
        name: &str,
        length: u16,
    ) -> Result<(), JsError> {
        // A fresh function holds neither key and no cache can name it yet, so its `length`
        // and `name` are plain shape additions.
        let length_key = PropertyKey::string(self.atom.length);
        self.create_shape_data_property(
            function,
            length_key,
            Value::number(f64::from(length)),
            FUNCTION_INFO_ATTRIBUTES,
        )?;
        let name_key = PropertyKey::string(self.intern_atom("name"));
        let name_atom = self.intern_atom(name);
        let name_value = self.heap.alloc_string(self.atom_value(name_atom));
        self.create_shape_data_property(function, name_key, name_value, FUNCTION_INFO_ATTRIBUTES)?;
        self.capture_function_name_for_atom(function, name_atom);
        Ok(())
    }

    /// The environment of a host function that runs operation `id`: the operation number alone for a
    /// plain callback, else the traced slots of its operation, data and constructibility.
    fn host_function_environment(
        &mut self,
        id: HostFunctionId,
        data: Option<Value>,
        constructible: bool,
    ) -> Value {
        // Plain callbacks need only the exact numeric operation index. A captured
        // callback adds ordinary traced environment slots, not a side registry.
        match (data, constructible) {
            (None, false) => Value::number(f64::from(id.0)),
            (data, constructible) => {
                let count = if constructible {
                    HostEnvironmentSlot::CONSTRUCTOR_COUNT
                } else {
                    HostEnvironmentSlot::COUNT
                };
                let mut slots = [Value::UNDEFINED; HostEnvironmentSlot::CONSTRUCTOR_COUNT];
                slots[HostEnvironmentSlot::Operation as usize] = Value::number(f64::from(id.0));
                slots[HostEnvironmentSlot::Data as usize] = data.unwrap_or(Value::UNDEFINED);
                if constructible {
                    slots[HostEnvironmentSlot::Constructible as usize] = Value::TRUE;
                }
                self.native_environment(&slots[..count])
            }
        }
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
        for id in self.host.global_functions() {
            let Some(name) = self
                .host
                .function_descriptor(id.0 as usize)
                .ok_or_else(|| JsError("unknown host function index".into()))?
                .global
            else {
                continue;
            };
            let function = self.create_host_function(id)?;
            // A host's globals are its platform's operations (timers, `fetch`,
            // `structuredClone`), enumerable as WebIDL makes a global's operations and as
            // Node defines them, unlike the language's own non-enumerable builtins.
            let atom = self.intern_atom(name);
            self.set_property_with_attributes(
                self.realm.globals,
                atom,
                function,
                PropertyAttributes::data(true, true, true),
            )?;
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
    pub fn host_operation_index(&self, environment: Value) -> Option<u32> {
        environment
            .as_number()
            .or_else(|| {
                self.heap
                    .environment_slot(environment, HostEnvironmentSlot::Operation as usize)
                    .and_then(Value::as_number)
            })
            .filter(|value| {
                value.is_finite()
                    && value.fract() == 0.0
                    && *value >= 0.0
                    && *value <= f64::from(u32::MAX)
            })
            .map(|value| value as u32)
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
                if matches!(function.kind, FunctionKind::Native(Native::HostFunction)) {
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
