//! embedding API: realm scripts.

use super::*;

impl Vm {
    pub(crate) fn embedding_define_descriptor(
        &mut self,
        object: RootId,
        key: RootId,
        descriptor: RootId,
    ) -> Result<Value, JsError> {
        let args = [
            self.embedding_value(object)?,
            self.embedding_value(key)?,
            self.embedding_value(descriptor)?,
        ];
        let program = self.embedding_program()?;
        self.object_define_property(&program, &args)
    }

    pub(crate) fn embedding_own_descriptor(
        &mut self,
        root: RootId,
        key: RootId,
    ) -> Result<Value, JsError> {
        let value = self.embedding_value(root)?;
        let key = self.embedding_value(key)?;
        let program = self.embedding_program()?;
        self.object_get_own_property_descriptor(&program, &[value, key])
    }

    pub(crate) fn global_root(&mut self) -> Result<RootId, JsError> {
        self.embedding_program()?;
        Ok(self.root(self.core.realm.globals))
    }

    /// Creates a realm and returns its global object.
    pub(crate) fn create_embedding_realm(&mut self) -> Result<Value, JsError> {
        let program = self.embedding_program()?;
        self.create_realm_global(&program)
    }

    /// Evaluates host Script source as a global Script of the realm owning `global`.
    pub(crate) fn evaluate_embedding_script_in_realm(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
    ) -> Result<Value, JsError> {
        self.with_embedding_realm(global, |vm| {
            vm.evaluate_embedding_global_script(source, name)
        })
    }

    pub(crate) fn evaluate_embedding_specialized_script_in_realm_with_origin(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        origin: (u32, u32),
    ) -> Result<Value, JsError> {
        self.with_embedding_realm(global, |vm| {
            vm.evaluate_embedding_specialized_script_with_origin(source, name, Some(origin))
        })
    }

    pub(crate) fn prepare_embedding_specialized_script_in_realm_with_origin(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        origin: (u32, u32),
    ) -> Result<crate::PreparedScript, JsError> {
        self.with_embedding_realm(global, |vm| {
            vm.prepare_embedding_specialized_script(source, name, Some(origin))
        })
    }

    pub(crate) fn evaluate_embedding_prepared_script_in_realm(
        &mut self,
        global: RootId,
        prepared: &crate::PreparedScript,
    ) -> Result<Value, JsError> {
        self.with_embedding_realm(global, |vm| vm.evaluate_embedding_prepared_script(prepared))
    }

    pub(crate) fn compile_embedding_script_in_realm(
        &mut self,
        global: RootId,
        source: &str,
        name: &str,
        origin: (u32, u32),
    ) -> Result<crate::CompiledScript, JsError> {
        self.with_embedding_realm(global, |vm| {
            vm.compile_embedding_host_script(source, name, origin)
        })
    }

    /// `compile_embedding_script_in_realm` for host source the caller owns.
    pub(crate) fn compile_embedding_owned_script_in_realm(
        &mut self,
        global: RootId,
        source: std::rc::Rc<String>,
        name: &str,
        origin: (u32, u32),
    ) -> Result<crate::CompiledScript, JsError> {
        self.with_embedding_realm(global, |vm| {
            vm.compile_embedding_owned_host_script(source, name, origin)
        })
    }

    pub(crate) fn evaluate_embedding_compiled_script_in_realm(
        &mut self,
        global: RootId,
        script: &crate::CompiledScript,
    ) -> Result<Value, JsError> {
        self.with_embedding_realm(global, |vm| vm.evaluate_embedding_compiled_script(script))
    }

    pub(super) fn with_embedding_realm<T>(
        &mut self,
        global: RootId,
        run: impl FnOnce(&mut Self) -> Result<T, JsError>,
    ) -> Result<T, JsError> {
        let global = self.embedding_value(global)?;
        if !self.is_realm_global(global) {
            let program = self.embedding_program()?;
            return Err(self.type_error(&program, "value is not a realm global object".into()));
        }
        let previous_global = self.switch_realm_global(global);
        let result = run(self);
        self.switch_realm_global(previous_global);
        result
    }

    /// Whether `value` is a realm's global object, live or parked.
    pub(in crate::vm) fn is_global_object(&self, value: Value) -> bool {
        value == self.core.realm.globals
            || self.core.realm.global_lexical_states.contains_key(&value)
            || self
                .realm
                .parked
                .as_ref()
                .is_some_and(|parked| parked.global == value)
    }

    pub(super) fn is_realm_global(&self, value: Value) -> bool {
        self.is_global_object(value)
            || self
                .realm
                .intrinsics
                .builtin_prototypes
                .contains_key(&(value, Native::Object))
    }

    pub(crate) fn embedding_enqueue_job(
        &mut self,
        callback: RootId,
        args: &[RootId],
    ) -> Result<(), JsError> {
        let callback = self.embedding_value(callback)?;
        let args = self.embedding_arguments(args)?;
        self.enqueue_job(callback, args);
        Ok(())
    }
}
