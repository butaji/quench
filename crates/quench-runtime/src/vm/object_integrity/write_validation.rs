//! object integrity builtins: write validation.

use super::*;
use crate::api::DescriptorFields;
use quench_rows::SlotIndex;

impl Vm {
    /// The receiver is the one that supplied the shape, before any store.
    #[inline]
    pub(in crate::vm) fn check_property_add(
        &self,
        data: &Object,
        key: PropertyKey,
    ) -> Result<(), JsError> {
        if !data.is_extensible(self.heap.extras_arena())
            && !key.symbol_value().is_some_and(|symbol| self.is_host_private_symbol(symbol))
        {
            return Err(JsError("cannot add property to non-extensible object".into()));
        }
        Ok(())
    }

    pub(in crate::vm) fn check_property_replace(
        &self,
        object: Value,
        key: PropertyKey,
        slot: SlotIndex,
    ) -> Result<(), JsError> {
        if self
            .property_attributes_at(object, key, Some(slot))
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
        descriptor: &DescriptorFields<RootId>,
    ) -> Result<(), JsError> {
        let object = self.heap.root_value(target).unwrap();
        let property = self.heap.root_value(key).unwrap();
        let current = self.object_get_own_property_descriptor(p, &[object, property])?;
        let current = if current.is_undefined() {
            None
        } else {
            let record = self.own_descriptor_record(current);
            Some(DescriptorFields::<RootId>::new(&mut self.heap, record))
        };
        let outcome = self.validate_define_record_rooted(p, target, descriptor, current.as_ref());
        if let Some(current) = current {
            current.release(&mut self.heap);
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
        descriptor: &DescriptorFields<RootId>,
        current: Option<&DescriptorFields<RootId>>,
    ) -> Result<(), JsError> {
        let object = self.heap.root_value(target).unwrap();
        let extensible = self.object_is_extensible(p, &[object])?;
        let record = descriptor.resolve(&self.heap);
        let current = current.map(|r| r.resolve(&self.heap));
        if !record.compatible_with(current, self.truthy(extensible), |a, b| self.same_value(a, b)) {
            return Err(self.expected_error(
                p,
                Expected::ProxyDefinePropertyTrapReturnedAnIncompatibleDescriptor,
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
        record: DescriptorFields<Value>,
        current: Option<DescriptorFields<Value>>,
    ) -> Result<(), JsError> {
        if record.configurable == Some(false)
            && current.is_none_or(|r| r.configurable == Some(true))
        {
            return Err(self.expected_error(
                p,
                Expected::ProxyDefinePropertyTrapIntroducedANonConfigurableProperty,
            ));
        }
        if current.is_some_and(|r| {
            r.has_data_fields() && r.configurable == Some(false) && r.writable == Some(true)
        }) && record.writable == Some(false)
        {
            return Err(self.expected_error(
                p,
                Expected::ProxyDefinePropertyTrapChangedANonWritableTargetProperty,
            ));
        }
        Ok(())
    }
}
