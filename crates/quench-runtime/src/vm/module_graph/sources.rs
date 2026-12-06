//! Module sources: registering native modules, a module's source value and tag, dynamic and synthetic module evaluation, and its local exports.

use super::*;

impl Vm {
    #[cfg(feature = "native-execution")]
    pub fn register_native_module(
        &mut self,
        native: crate::NativeJsProgram,
    ) -> Result<(), JsError> {
        let key = module_cache_key(&native.residual().source_name, "javascript");
        if self.core.realm.promise.modules.contains_key(&key) {
            return Err(JsError::validation(
                "duplicate native module identity".into(),
            ));
        }
        let program = self.store_native_module_program(native)?;
        let mut record = ModuleRecord::loading_static();
        record.program = Some(program);
        self.core.realm.promise.modules.insert(key, record);
        Ok(())
    }

    pub(in crate::vm) fn abstract_module_source_to_string_tag(&mut self, receiver: Value) -> Value {
        if !self.is_object_like(receiver)
            || !self
                .realm
                .promise
                .module_sources
                .values()
                .any(|module_source| *module_source == receiver)
        {
            return Value::UNDEFINED;
        }
        self.core.heap.alloc_string("ModuleSource".into())
    }

    /// The name of the running code's Script or Module, the referrer of its
    /// `import()` calls.
    pub(in crate::vm) fn active_script_or_module(&self, p: &ResidualProgram) -> std::rc::Rc<str> {
        self.program_state
            .programs
            .script_or_module(self.program_state.active_program)
            .unwrap_or_else(|| std::rc::Rc::from(p.source_name.as_str()))
    }

    pub(in crate::vm) fn module_source_value(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
    ) -> Result<Value, JsError> {
        if !self.core.host.has_module_source(module) {
            return self.syntax_error_result(
                p,
                &format!(
                    "Source phase import object is not defined for module '{}'",
                    module.name
                ),
            );
        }
        let identity = crate::module_identity::normalize(std::path::Path::new(&module.name));
        if let Some(value) = self.core.realm.promise.module_sources.get(&identity) {
            return Ok(*value);
        }
        let prototype_atom = self.prototype_atom();
        let constructor = self.native_value(Native::AbstractModuleSource);
        let prototype = self
            .own_property(constructor, prototype_atom)
            .unwrap_or(self.prototypes.object_proto);
        let value = self.core.heap.alloc_object(Self::empty_object(prototype));
        self.core
            .realm
            .promise
            .module_sources
            .insert(identity, value);
        Ok(value)
    }

    /// The `bytes` module value: an immutable Uint8Array over the module's bytes.
    fn module_bytes_value(&mut self, module: &ModuleSource) -> Value {
        let bytes = module.bytes().to_vec();
        let length = bytes.len();
        let kind = crate::heap::TypedArrayKind::Uint8;
        let buffer = self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(self.prototypes.array_buffer_proto)),
            bytes: bytes.into(),
            shared: false,
            detached: false,
            max_byte_length: length,
            resizable: false,
            immutable: true,
        });
        let value = self.core.heap.alloc(Cell::TypedArray {
            object: Box::new(crate::heap::BufferViewObject {
                native: crate::heap::NativeView::typed(kind),
                object: Self::empty_object(self.typed_array_proto(kind)),
                offset: 0,
            }),
            buffer,
            length: crate::heap::ViewLength::fixed(length),
        });
        value
    }

    pub(in crate::vm) fn evaluate_dynamic_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        module_type: &str,
        phase: crate::bytecode::ModuleRequestPhase,
    ) -> Result<Value, JsError> {
        if phase == crate::bytecode::ModuleRequestPhase::Source {
            return self.module_source_value(p, module);
        }
        match module_type {
            "bytes" => {
                let value = self.module_bytes_value(module);
                self.module_namespace_default(value)
            }
            "text" => {
                let source = self
                    .core
                    .heap
                    .alloc_string(JsString::from_str(&module.source));
                self.module_namespace_default(source)
            }
            "json" => {
                let source = self
                    .core
                    .heap
                    .alloc_string(JsString::from_str(&module.source));
                let value = self.json_parse(p, &[source])?;
                self.module_namespace_default(value)
            }
            "javascript" => self.evaluate_javascript_module(p, module),
            _ => Err(self.type_error(p, "unsupported dynamic import type".into())),
        }
    }

    pub(in crate::vm) fn evaluate_static_synthetic_module(
        &mut self,
        p: &ResidualProgram,
        module: &ModuleSource,
        module_type: &str,
    ) -> Result<Value, JsError> {
        let key = module_cache_key(&module.name, module_type);
        if let Some(outcome) = self
            .realm
            .promise
            .modules
            .get(&key)
            .map(|record| record.outcome)
        {
            return match outcome {
                ModuleOutcome::Evaluated(namespace) | ModuleOutcome::Deferred(namespace) => {
                    Ok(namespace)
                }
                ModuleOutcome::Errored(reason) => Err(JsError::thrown(
                    reason,
                    "synthetic module evaluation failed".into(),
                )),
                ModuleOutcome::Pending(_) => Err(self.type_error(
                    p,
                    "synthetic module is not ready for synchronous evaluation".into(),
                )),
            };
        }
        let namespace = self.evaluate_dynamic_module(
            p,
            module,
            module_type,
            crate::bytecode::ModuleRequestPhase::Evaluation,
        )?;
        self.core
            .realm
            .promise
            .modules
            .insert(key, ModuleRecord::materialized(namespace));
        Ok(namespace)
    }

    pub(in crate::vm) fn reject_module_instantiation(
        &mut self,
        p: &ResidualProgram,
        cache_key: &str,
        error: JsError,
    ) -> Result<(), JsError> {
        // A source rejected before its record exists (an early error) has nothing to retry.
        let Some(record) = self.core.realm.promise.modules.get_mut(cache_key) else {
            return Err(error);
        };
        let waiters = record
            .retry_instantiation()
            .ok_or_else(|| self.type_error(p, "module was not being instantiated".into()))?;
        // Queued imports own their promises outside the module record. Return
        // the transient error to that job instead of leaving it waiting on an
        // unlinked record that deliberately does not cache the error.
        if waiters.is_empty() {
            return Err(error);
        }
        let reason = self.thrown_value_for(p, error);
        self.settle_module_waiters(p, cache_key, waiters, PromiseState::Rejected, reason)
    }

    pub(in crate::vm) fn root_module_local_exports(
        &self,
        locals: Vec<(String, String)>,
    ) -> Option<Vec<(String, StaticModuleValue)>> {
        self.module_local_exports(ProgramId::MAIN, locals)
    }

    pub(in crate::vm) fn module_local_exports(
        &self,
        program: ProgramId,
        locals: Vec<(String, String)>,
    ) -> Option<Vec<(String, StaticModuleValue)>> {
        let residual = self.program_state.programs.get(program)?;
        let slots = local_slots(residual.functions.first()?);
        locals
            .into_iter()
            .map(|(local, exported)| {
                // A stored module shares the VM's atom ids, so the VM finds its local's atom
                // without scanning the program's (and so the VM's) whole table.
                let local_atom = self.lookup_atom(&local)?;
                let slot = *slots.get(&local_atom)?;
                Some((
                    exported,
                    StaticModuleValue::Binding {
                        program,
                        slot: u16::try_from(slot).ok()?,
                        value: self
                            .programs
                            .module_environment(program)
                            .and_then(|environment| {
                                self.core.heap.environment_slot(environment, slot)
                            })
                            .filter(|value| !value.is_deleted())
                            .unwrap_or(Value::UNDEFINED),
                    },
                ))
            })
            .collect()
    }
}
