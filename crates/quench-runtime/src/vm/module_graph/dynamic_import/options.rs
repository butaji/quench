//! The attributes of a dynamic import: its `with` (or legacy `assert`) object and the module type it names.

use super::*;

impl Vm {
    pub(super) fn validate_dynamic_import_options(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Option<String>, JsError> {
        if options.is_undefined() {
            return Ok(None);
        }
        if !self.is_object_like(options) {
            return Err(self.type_error(p, "dynamic import options must be an object".into()));
        }
        let with_atom = self.intern_atom("with");
        let mut attributes = self.get_property(p, options, with_atom)?;
        if attributes.is_undefined() {
            let assert_atom = self.intern_atom("assert");
            attributes = self.get_property(p, options, assert_atom)?;
        }
        if attributes.is_undefined() {
            return Ok(None);
        }
        if !self.is_object_like(attributes) {
            return Err(self.type_error(p, "dynamic import attributes must be an object".into()));
        }
        let keys = self.object_own_keys(p, attributes)?;
        let Some(elements) = self.core.heap.array_elements(keys) else {
            return Err(JsError(
                "dynamic import own keys result is not an array".into(),
            ));
        };
        let keys = elements.to_vec();
        let mut module_type = None;
        for key in keys {
            if let Some(value) = self.dynamic_import_type_attribute(p, attributes, key)? {
                module_type = Some(value);
            }
        }
        Ok(module_type)
    }

    /// The `type` attribute named by one own key of the attributes object, when that key is
    /// an enumerable `type` string; `None` for keys that name no module type.
    fn dynamic_import_type_attribute(
        &mut self,
        p: &ResidualProgram,
        attributes: Value,
        key: Value,
    ) -> Result<Option<String>, JsError> {
        let key_name = match self.core.heap.get(key) {
            _ if let Some(value) = self.core.heap.string(key) => {
                Some(value.host_string().to_owned())
            }
            _ if self.core.heap.is_symbol(key) => return Ok(None),
            _ => return Err(JsError("invalid import attribute key".into())),
        };
        let descriptor = self.object_get_own_property_descriptor(p, &[attributes, key])?;
        if descriptor.is_undefined() {
            return Ok(None);
        }
        let enumerable_atom = self.intern_atom("enumerable");
        let enumerable = self.get_property(p, descriptor, enumerable_atom)?;
        if !self.truthy(enumerable) {
            return Ok(None);
        }
        let value = self.get_index(p, attributes, key)?;
        if !self.core.heap.is_string(value) {
            return Err(
                self.type_error(p, "dynamic import attribute values must be strings".into())
            );
        }
        if key_name.as_deref() == Some("type")
            && let Some(value) = self.core.heap.string(value)
        {
            return Ok(Some(value.host_string().to_owned()));
        }
        Ok(None)
    }
}
