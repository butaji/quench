//! object descriptor builtins: descriptor lookup.

use super::*;
use crate::api::DescriptorFields;

impl Vm {
    /// ToPropertyDescriptor's record of the fields it read, in `descriptor_field_atoms` order.
    pub(super) fn descriptor_record(
        &mut self,
        p: &ResidualProgram,
        [enumerable, configurable, value, writable, getter, setter]: [Option<Value>;
            DESCRIPTOR_FIELDS],
    ) -> Result<DescriptorFields<Value>, JsError> {
        self.checked_accessor(p, getter)?;
        self.checked_accessor(p, setter)?;
        let [writable, enumerable, configurable] =
            [writable, enumerable, configurable].map(|field| field.map(|value| self.truthy(value)));
        let record = DescriptorFields::<Value> {
            value,
            writable,
            enumerable,
            configurable,
            get: getter,
            set: setter,
        };
        if record.has_accessor_fields() && record.has_data_fields() {
            return Err(self.type_error(
                p,
                "Property descriptor cannot mix accessor and data fields".into(),
            ));
        }
        Ok(record)
    }

    pub(in crate::vm) fn own_descriptor_record(
        &mut self,
        descriptor: Value,
    ) -> DescriptorFields<Value> {
        let atoms = &self.atom.runtime;
        let fields = [
            atoms.value,
            atoms.writable,
            atoms.enumerable,
            atoms.configurable,
            atoms.get,
            atoms.set,
        ]
        .map(|atom| self.own_property(descriptor, atom));
        let [value, writable, enumerable, configurable, getter, setter] = fields;
        DescriptorFields::<Value> {
            value,
            writable: writable.map(|v| self.truthy(v)),
            enumerable: enumerable.map(|v| self.truthy(v)),
            configurable: configurable.map(|v| self.truthy(v)),
            get: getter,
            set: setter,
        }
    }

    /// `target.[[GetOwnProperty]](key)` as a complete descriptor record, as a Proxy trap's
    /// invariant checks read it: a Proxy target answers through its own trap, any other
    /// target through `ordinary_get_own_property`, which makes no descriptor object. `key` is
    /// a property key; the caller keeps both rooted.
    pub(in crate::vm) fn own_property_descriptor_record(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Option<DescriptorFields<Value>>, JsError> {
        if matches!(self.heap.get(target), Some(Cell::Proxy { .. })) {
            let descriptor = self.object_get_own_property_descriptor(p, &[target, key])?;
            return Ok((!descriptor.is_undefined()).then(|| self.own_descriptor_record(descriptor)));
        }
        Ok(self
            .ordinary_get_own_property(p, target, key)?
            .map(|(value, attributes)| {
                if attributes.accessor {
                    DescriptorFields::<Value> {
                        value: None,
                        writable: None,
                        enumerable: Some(attributes.enumerable),
                        configurable: Some(attributes.configurable),
                        get: Some(attributes.getter.unwrap_or(Value::UNDEFINED)),
                        set: Some(attributes.setter.unwrap_or(Value::UNDEFINED)),
                    }
                } else {
                    DescriptorFields::<Value> {
                        value: Some(value),
                        writable: Some(attributes.writable),
                        enumerable: Some(attributes.enumerable),
                        configurable: Some(attributes.configurable),
                        get: None,
                        set: None,
                    }
                }
            }))
    }
}
