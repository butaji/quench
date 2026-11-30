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
        let object = self.heap.root_value(target).unwrap();
        let property = self.heap.root_value(key).unwrap();
        let current = self.object_get_own_property_descriptor(p, &[object, property])?;
        let current = if current.is_undefined() {
            None
        } else {
            let record = self.own_descriptor_record(current);
            Some(super::super::property_definition::RootedPropertyDescriptor::new(
                &mut self.heap,
                record,
            ))
        };
        let outcome = (|| {
            let object = self.heap.root_value(target).unwrap();
            let extensible = self.object_is_extensible(p, &[object])?;
            let record = descriptor.resolve(&self.heap);
            let current = current.as_ref().map(|r| r.resolve(&self.heap));
            if !record.compatible_with(current, self.truthy(extensible), |a, b| {
                self.same_value(a, b)
            }) {
                return Err(self.type_error(
                    p,
                    "proxy defineProperty trap returned an incompatible descriptor".into(),
                ));
            }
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
        })();
        if let Some(current) = current {
            current.release(&mut self.heap);
        }
        outcome
    }
}
