//! The two consumers of host declarations. New records take the callback
//! as a slot value. Existing holders retain ordinary property-write semantics.
use super::*;

/// Only allocation issues this single-use proof of the global slots.
pub(in crate::vm) struct GlobalSlots(Option<crate::HostGlobals>);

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
        let function = self.binding_callback(binding);
        let atom = self.intern_atom(binding.key());
        self.set_property_with_attributes(target, atom, function, DEFAULT_PROPERTY_ATTRIBUTES)
    }

    fn binding_callback(&mut self, binding: crate::HostBinding<'_>) -> Value {
        self.host_callback(
            binding.id(),
            binding.name,
            binding.length,
            Binding::Function(&[]),
            None,
        )
    }

    /// Reserve the final layout before callbacks capture the realm identity.
    /// Only the bare scope leaves this object untouched until host publication.
    pub(in crate::vm) fn allocate_globals(&mut self, scope: builtins::RealmScope) -> GlobalSlots {
        let record = match scope {
            builtins::RealmScope::Bare => self.host.global_record(),
            builtins::RealmScope::Core | builtins::RealmScope::Complete => None,
        };
        self.realm.globals = match record {
            Some(record) => {
                let rows = record.bindings();
                let shape = self.declared_record_shape(rows.iter().map(|row| row.key()));
                let slots = vec![Value::UNDEFINED; rows.len()];
                self.heap.alloc_object_with_properties(Value::NULL, shape, &slots)
            }
            None => self.heap.alloc_object(Self::empty_object(Value::NULL)),
        };
        GlobalSlots(record)
    }

    pub(in crate::vm) fn initialize_host(
        &mut self,
        GlobalSlots(record): GlobalSlots,
        projected: Option<crate::entry_runtime::ScalarEntryInitializer>,
    ) -> Result<(), JsError> {
        match record {
            Some(record) => {
                for (slot, &row) in record.bindings().iter().enumerate() {
                    let callback = self.binding_callback(row);
                    self.heap.property_set(self.realm.globals, slot, callback);
                }
            }
            None => {
                for &row in crate::HostGlobals::for_host(&*self.host).iter() {
                    self.install_binding(self.realm.globals, row)?;
                }
            }
        }
        let mut context = NativeContext::new(self);
        match projected {
            Some(initialize) => initialize(&mut context),
            None => (context.host_statics().initialize)(&mut context),
        }
        .map_err(|error| context.finish_error(error))
    }
}
