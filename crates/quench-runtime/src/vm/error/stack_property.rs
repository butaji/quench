//! error objects: stack property.

use super::*;
use crate::api::DescriptorFields;

/// The roots `Error.prototype`'s stack getter keeps while it formats a stack: the error constructor
/// and `Error.prepareStackTrace`.
const STACK_GETTER_ROOTS: usize = 2;

impl Vm {
    pub(in crate::vm) fn error_stack_getter(
        &mut self,
        program: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        let records = match self.object_data(receiver).and_then(|object| object.stack_data(self.heap.extras_arena())) {
            Some(StackData::Formatted(value)) => return Ok(*value),
            Some(StackData::Captured { records, .. }) => records.clone(),
            _ => return Ok(Value::UNDEFINED),
        };

        let receiver_root = self.heap.root(receiver);
        let mut roots = Vec::with_capacity(STACK_GETTER_ROOTS);
        let outcome = self.format_error_stack(program, receiver_root, &records, &mut roots);
        if let Ok(value) = outcome {
            let target = self.heap.root_value(receiver_root).unwrap();
            if let Some(mut object) = self.heap.object_mutation(target) {
                object.set_stack_data(StackData::Formatted(value));
            }
        }
        for root in roots {
            self.heap.release_root(root);
        }
        self.heap.release_root(receiver_root);
        outcome
    }

    /// The formatted stack of the error `receiver_root`: through the stack formatter when the
    /// host or realm has one, else through `Error.prepareStackTrace` when it is a function, else
    /// as the default text. The roots it makes are recorded in `roots`.
    fn format_error_stack(
        &mut self,
        program: &ResidualProgram,
        receiver_root: RootId,
        records: &[CallSiteRecord],
        roots: &mut Vec<RootId>,
    ) -> Result<Value, JsError> {
        if let Some(formatter) = self.stack_formatter(program)? {
            return self.call_stack_formatter(program, formatter, receiver_root, records);
        }
        let Some(constructor) = self
            .realm
            .intrinsics
            .error_intrinsics
            .get(&self.realm.globals)
            .map(|intrinsics| intrinsics.constructor)
        else {
            return self.error_default_stack(program, receiver_root, records);
        };
        roots.push(self.heap.root(constructor));
        let prepare_atom = crate::vm::static_atoms::static_atom!("prepareStackTrace");
        let prepare = self.get_property(program, constructor, prepare_atom)?;
        roots.push(self.heap.root(prepare));
        if self.is_function(prepare) {
            self.call_prepare_stack_trace(program, receiver_root, records, roots)
        } else {
            self.error_default_stack(program, receiver_root, records)
        }
    }

    /// The stack formatter of the realm: the one it was given, else the host's, when there is one.
    fn stack_formatter(&mut self, program: &ResidualProgram) -> Result<Option<Value>, JsError> {
        let realm_formatter = self
            .realm
            .intrinsics
            .error_intrinsics
            .get(&self.realm.globals)
            .and_then(|intrinsics| intrinsics.host_formatter);
        Ok(match realm_formatter {
            Some(formatter) => Some(formatter),
            None => match self.host.error_stack_formatter() {
                Some(root) => Some(self.heap.root_value(root).ok_or_else(|| {
                    self.expected_error(program, Expected::HostStackFormatterRootExpired)
                })?),
                None => None,
            },
        })
    }

    /// Calls the stack formatter `formatter` with the realm's global, the error and its call sites.
    fn call_stack_formatter(
        &mut self,
        program: &ResidualProgram,
        formatter: Value,
        receiver_root: RootId,
        records: &[CallSiteRecord],
    ) -> Result<Value, JsError> {
        let formatter_root = self.heap.root(formatter);
        let global_root = self.heap.root(self.realm.globals);
        let result = (|| {
            let sites = self.error_call_site_array(program, records)?;
            let sites_root = self.heap.root(sites);
            let formatter = self.heap.root_value(formatter_root).unwrap();
            let global = self.heap.root_value(global_root).unwrap();
            let target = self.heap.root_value(receiver_root).unwrap();
            let sites = self.heap.root_value(sites_root).unwrap();
            let result = self.call_value(
                program,
                formatter,
                Value::UNDEFINED,
                &[global, target, sites],
            );
            self.heap.release_root(sites_root);
            result
        })();
        self.heap.release_root(global_root);
        self.heap.release_root(formatter_root);
        result
    }

    /// Calls `Error.prepareStackTrace`, whose roots (the constructor and the function) are the
    /// first two of `roots`, with the error and its call sites.
    fn call_prepare_stack_trace(
        &mut self,
        program: &ResidualProgram,
        receiver_root: RootId,
        records: &[CallSiteRecord],
        roots: &[RootId],
    ) -> Result<Value, JsError> {
        let sites = self.error_call_site_array(program, records)?;
        let sites_root = self.heap.root(sites);
        let target = self.heap.root_value(receiver_root).unwrap();
        let constructor = self.heap.root_value(roots[0]).unwrap();
        let prepare = self.heap.root_value(roots[1]).unwrap();
        let sites = self.heap.root_value(sites_root).unwrap();
        let result = self.call_value(program, prepare, constructor, &[target, sites]);
        self.heap.release_root(sites_root);
        result
    }

    pub(super) fn error_default_stack(
        &mut self,
        program: &ResidualProgram,
        receiver: RootId,
        records: &[CallSiteRecord],
    ) -> Result<Value, JsError> {
        let target = self.heap.root_value(receiver).unwrap();
        let header = self.error_to_string(program, target)?;
        let header = self.coerce_js_string(program, header)?;
        let mut stack = super::super::wtf16::JsStringBuilder::default();
        stack.append(&header);
        let prefix = JsString::from_text("\n    at ");
        for record in records {
            stack.append(&prefix);
            stack.append(&self.format_call_site(program, record)?);
        }
        let stack = self.string_build_result(program, stack.finish())?;
        Ok(self.heap.alloc_string(stack))
    }

    pub(in crate::vm) fn error_capture_stack_trace(
        &mut self,
        program: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target = args.first().copied().unwrap_or(Value::UNDEFINED);
        self.require_object(program, target, Expected::InvalidArgument)?;
        let data = self.captured_stack_data(args.get(1).copied().unwrap_or(Value::UNDEFINED));
        let target_root = self.heap.root(target);
        let result = (|| {
            let target = self.heap.root_value(target_root).unwrap();
            if self.object_data(target).is_none() {
                return Err(self.expected_error(program, Expected::ErrorCaptureStackTraceTargetMustBeAnObject));
            }
            self.install_error_stack(program, target, data)?;
            Ok(Value::UNDEFINED)
        })();
        self.heap.release_root(target_root);
        result
    }

    /// The stack a constructed error whose `stack` accessor is already defined
    /// (`define_error_stack_property`) captures: its call sites, trimmed through
    /// `constructor_opt`, without defining the accessor again.
    pub(super) fn capture_constructed_error_stack(&mut self, error: Value, constructor_opt: Value) {
        let data = self.captured_stack_data(constructor_opt);
        self.heap
            .set_object_stack_data(error, data)
            .expect("a constructed error is an object");
    }

    pub(super) fn define_error_stack_property(
        &mut self,
        program: &ResidualProgram,
        target: Value,
    ) -> Result<(), JsError> {
        let Some(intrinsics) = self
            .realm
            .intrinsics
            .error_intrinsics
            .get(&self.realm.globals)
            .copied()
        else {
            return Ok(());
        };
        let getter = intrinsics.stack_getter;
        let setter = intrinsics.stack_setter;
        let atom = crate::vm::static_atoms::static_atom!("stack");
        let key = self.atom_string(atom);
        self.define_property_or_throw(
            program,
            target,
            key,
            DescriptorFields::<Value> {
                value: None,
                writable: None,
                enumerable: Some(false),
                configurable: Some(true),
                get: Some(getter),
                set: Some(setter),
            },
        )?;
        Ok(())
    }

    pub(in crate::vm) fn install_error_stack(
        &mut self,
        program: &ResidualProgram,
        target: Value,
        data: StackData,
    ) -> Result<(), JsError> {
        self.define_error_stack_property(program, target)?;
        self.heap
            .set_object_stack_data(target, data)
            .expect("stack target remains object-like");
        Ok(())
    }

    pub(super) fn error_stack_trace_limit(&mut self) -> Option<usize> {
        let mut constructor = self
            .realm
            .intrinsics
            .error_intrinsics
            .get(&self.realm.globals)
            .map(|intrinsics| intrinsics.constructor)?;
        let atom = crate::vm::static_atoms::static_atom!("stackTraceLimit");
        loop {
            if self
                .property_attributes(constructor, PropertyKey::string(atom))
                .is_some_and(|attributes| attributes.accessor)
            {
                return None;
            }
            if let Some(value) = self.own_property(constructor, atom) {
                let number = value.as_number()?;
                return Some(if number.is_nan() || number <= 0.0 {
                    0
                } else if !number.is_finite() {
                    usize::MAX
                } else {
                    number.floor().min(usize::MAX as f64) as usize
                });
            }
            constructor = self.object_data(constructor)?.proto();
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn error_stack_setter(
        &mut self,
        _program: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let holds_stack = matches!(
            self.heap.object_stack_data(receiver),
            Some(StackData::Captured { .. } | StackData::Formatted(_))
        );
        if holds_stack
            && let Some(mut object) = self.heap.object_mutation(receiver)
        {
            object.set_stack_data(StackData::Formatted(value));
        }
        Ok(Value::UNDEFINED)
    }

    pub(super) fn install_error_stack_api(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
    ) -> Result<(), JsError> {
        let global = self
            .heap
            .function(constructor)
            .map_or(self.realm.globals, |function| self.record_realm(function));
        let (stack_getter, stack_setter) = self.install_stack_accessors(constructor, global)?;
        self.realm.intrinsics.error_intrinsics.insert(
            global,
            ErrorRealmIntrinsics {
                host_formatter: None,
                constructor,
                stack_getter,
                stack_setter,
                call_sites: None,
            },
        );
        self.set_builtin_named(
            program,
            constructor,
            crate::vm::static_atoms::static_atom!("captureStackTrace"),
            Native::ErrorCaptureStackTrace,
        )?;
        self.set_builtin_value_named(
            constructor,
            crate::vm::static_atoms::static_atom!("stackTraceLimit"),
            Value::number(DEFAULT_STACK_TRACE_LIMIT as f64),
        )?;
        self.set_builtin_value_named(constructor, crate::vm::static_atoms::static_atom!("prepareStackTrace"), Value::UNDEFINED)
    }

    /// The `stack` accessor pair of the error constructor `constructor` in `global`.
    fn install_stack_accessors(
        &mut self,
        constructor: Value,
        global: Value,
    ) -> Result<(Value, Value), JsError> {
        let (stack_getter, stack_setter) = if constructor == self.native_value(Native::Error) {
            (
                self.native_value(Native::ErrorStackGetter),
                self.native_value(Native::ErrorStackSetter),
            )
        } else {
            (
                self.native_in(Native::ErrorStackGetter, global, Some(global)),
                self.native_in(Native::ErrorStackSetter, global, Some(global)),
            )
        };
        self.set_builtin_function_name(stack_getter, crate::vm::static_atoms::static_atom!(""))?;
        self.set_builtin_function_name(stack_setter, crate::vm::static_atoms::static_atom!(""))?;
        Ok((stack_getter, stack_setter))
    }

    /// Publish only after the constructor, prototype and every method are linked.
    pub(super) fn call_site_intrinsics(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<Option<CallSiteIntrinsics>, JsError> {
        let global = self.realm.globals;
        let Some(entry) = self.realm.intrinsics.error_intrinsics.get(&global) else {
            return Ok(None);
        };
        if let Some(sites) = entry.call_sites {
            return Ok(Some(sites));
        }
        let sites = self.install_call_site_intrinsics(program, entry.constructor, global)?;
        self.realm.intrinsics.error_intrinsics.get_mut(&global)
            .expect("installing CallSite methods preserves the realm")
            .call_sites = Some(sites);
        Ok(Some(sites))
    }

    fn install_call_site_intrinsics(
        &mut self,
        program: &ResidualProgram,
        constructor: Value,
        global: Value,
    ) -> Result<CallSiteIntrinsics, JsError> {
        let call_site_constructor =
            if global == self.realm.globals && constructor == self.native_value(Native::Error) {
                self.native_value(Native::CallSiteConstructor)
            } else {
                self.native_in(Native::CallSiteConstructor, Value::NULL, Some(global))
            };
        self.set_builtin_function_name(call_site_constructor, crate::vm::static_atoms::static_atom!("CallSite"))?;
        let call_site_prototype = self
            .heap
            .alloc_object(Self::empty_object(self.realm_object_prototype(global)));
        self.set_named_constant(
            program,
            call_site_constructor,
            crate::vm::static_atoms::static_atom!("prototype"),
            call_site_prototype,
        )?;
        self.set_builtin_value_named(call_site_prototype, crate::vm::static_atoms::static_atom!("constructor"), call_site_constructor)?;
        self.install_call_site_methods(constructor, global, call_site_prototype)?;
        Ok(CallSiteIntrinsics {
            constructor: call_site_constructor,
            prototype: call_site_prototype,
        })
    }

    /// Installs the `CALL_SITE_METHODS` on the `CallSite` prototype `call_site_prototype`.
    fn install_call_site_methods(
        &mut self,
        constructor: Value,
        global: Value,
        call_site_prototype: Value,
    ) -> Result<(), JsError> {
        for &(name, native) in CALL_SITE_METHODS {
            let function = if constructor == self.native_value(Native::Error) {
                self.native_value(native)
            } else {
                self.native_in(native, Value::NULL, Some(global))
            };
            self.set_builtin_function_name(function, name)?;
            self.set_property_with_attributes(
                call_site_prototype,
                name,
                function,
                PropertyAttributes::FROZEN,
            )?;
        }
        Ok(())
    }
}
