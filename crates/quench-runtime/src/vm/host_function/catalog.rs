//! The two consumers of host declarations. New records take the callback
//! as a slot value. Existing holders retain ordinary property-write semantics.
use super::*;

impl Vm {
    pub(crate) fn install_host_function(
        &mut self,
        target: Value,
        key: &str,
        id: HostFunctionId,
    ) -> Result<(), JsError> {
        let binding = crate::HostBinding::named(id, key, self.host_descriptor(id)?);
        self.install_binding(target, binding)
    }

    pub(in crate::vm) fn record_method(&mut self, id: HostFunctionId) -> Result<Value, JsError> {
        let descriptor = self.host_descriptor(id)?;
        Ok(self.host_callback(
            id,
            descriptor.name,
            descriptor.length,
            Binding::Function(&[]),
            None,
        ))
    }

    /// Install one resolved member. The property's key can alias the operation.
    fn install_binding(
        &mut self,
        target: Value,
        binding: crate::HostBinding<'_>,
    ) -> Result<(), JsError> {
        let function = self.host_callback(
            binding.id(),
            binding.name,
            binding.length,
            Binding::Function(&[]),
            None,
        );
        let atom = self.intern_atom(binding.key());
        self.set_property_with_attributes(target, atom, function, DEFAULT_PROPERTY_ATTRIBUTES)
    }

    pub(in crate::vm) fn initialize_host(&mut self) -> Result<(), JsError> {
        for global in self.host.global_functions().iter() {
            self.install_binding(self.realm.globals, *global)?;
        }
        let mut context = NativeContext::new(self);
        (context.host_statics().initialize)(&mut context)
            .map_err(|error| context.finish_error(error))
    }
}
