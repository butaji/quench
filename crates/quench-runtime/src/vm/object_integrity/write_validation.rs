//! object integrity builtins: write validation.

use super::*;

impl Vm {
    pub(in crate::vm) fn check_property_write(
        &self,
        object: Value,
        atom: Atom,
        exists: bool,
    ) -> Result<(), JsError> {
        self.check_property_key_write(object, PropertyKey::string(atom), exists)
    }

    pub(in crate::vm) fn check_property_key_write(
        &self,
        object: Value,
        key: PropertyKey,
        exists: bool,
    ) -> Result<(), JsError> {
        if !exists
            && !key
                .symbol_value()
                .is_some_and(|symbol| self.is_host_private_symbol(symbol))
            && self
                .object_data(object)
                .is_some_and(|object| !object.is_extensible())
        {
            return Err(JsError(
                "cannot add property to non-extensible object".into(),
            ));
        }
        if exists
            && self
                .property_attributes(object, key)
                .is_some_and(|attributes| !attributes.writable)
        {
            return Err(JsError("cannot write non-writable property".into()));
        }
        Ok(())
    }

    pub(in crate::vm) fn validate_proxy_define_property_record(
        &mut self,
        p: &ResidualProgram,
        target: RootId,
        key: RootId,
        descriptor: &super::super::property_definition::RootedPropertyDescriptor,
    ) -> Result<(), JsError> {
        let object = self.core.heap.root_value(target).unwrap();
        let property = self.core.heap.root_value(key).unwrap();
        let current = self.object_get_own_property_descriptor(p, &[object, property])?;
        let current = if current.is_undefined() {
            None
        } else {
            let record = self.own_descriptor_record(current);
            Some(
                super::super::property_definition::RootedPropertyDescriptor::new(
                    &mut self.core.heap,
                    record,
                ),
            )
        };
        let outcome = self.validate_define_record_rooted(p, target, descriptor, current.as_ref());
        if let Some(current) = current {
            current.release(&mut self.core.heap);
        }
        outcome
    }

    /// The checks of a proxy's `defineProperty` trap answer, with the target and the descriptor
    /// rooted: the record must be compatible with the target's `current` descriptor, and must not
    /// make a property non-configurable or non-writable that the target has not.
    fn validate_define_record_rooted(
        &mut self,
        p: &ResidualProgram,
        target: RootId,
        descriptor: &super::super::property_definition::RootedPropertyDescriptor,
        current: Option<&super::super::property_definition::RootedPropertyDescriptor>,
    ) -> Result<(), JsError> {
        let object = self.core.heap.root_value(target).unwrap();
        let extensible = self.object_is_extensible(p, &[object])?;
        let record = descriptor.resolve(&self.core.heap);
        let current = current.map(|r| r.resolve(&self.core.heap));
        if !record.compatible_with(current, self.truthy(extensible), |a, b| {
            self.same_value(a, b)
        }) {
            return Err(self.type_error(
                p,
                "proxy defineProperty trap returned an incompatible descriptor".into(),
            ));
        }
        self.check_define_configurability(p, record, current)
    }

    /// The configurability and writability checks of `validate_define_record_rooted`: a trap may
    /// not report a property non-configurable that the target has configurable, nor make a
    /// non-writable one of a target property that is writable and non-configurable.
    fn check_define_configurability(
        &mut self,
        p: &ResidualProgram,
        record: PropertyDescriptorRecord,
        current: Option<PropertyDescriptorRecord>,
    ) -> Result<(), JsError> {
        if record.configurable == Some(false)
            && current.is_none_or(|r| r.configurable == Some(true))
        {
            return Err(self.type_error(
                p,
                "proxy defineProperty trap introduced a non-configurable property".into(),
            ));
        }
        if current.is_some_and(|r| {
            r.has_data_fields() && r.configurable == Some(false) && r.writable == Some(true)
        }) && record.writable == Some(false)
        {
            return Err(self.type_error(
                p,
                "proxy defineProperty trap changed a non-writable target property".into(),
            ));
        }
        Ok(())
    }
}
