//! The object's brand, its structured-serialization policy, boxed and stack data, realm override, and descriptor hooks.

use super::*;

impl Object {
    /// Presence of [[ErrorData]] is the unforgeable Error brand.
    pub(crate) fn error(proto: Value, extras: &mut ExtrasArena, elements: &mut ElementArena) -> Self {
        let mut object = Self::new(proto);
        object.rare_mut(extras, elements).brand = ObjectBrand::Error;
        object
    }

    /// How structured serialization treats this object.
    pub(crate) fn set_structured_serialization(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        policy: StructuredSerialization,
    ) {
        self.rare_mut(extras, elements).structured_serialization = policy;
    }

    pub(crate) fn structured_serialization(&self, extras: &impl ExtrasRead) -> StructuredSerialization {
        self.rare(extras)
            .map_or(StructuredSerialization::Ordinary, |rare| {
                rare.structured_serialization
            })
    }

    pub(crate) fn forbid_structured_transfer(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.rare_mut(extras, elements).structured_transfer_forbidden = true;
    }

    pub(crate) fn is_structured_transfer_forbidden(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .is_some_and(|rare| rare.structured_transfer_forbidden)
    }

    pub(crate) fn has_error_data(&self, extras: &impl ExtrasRead) -> bool {
        self.brand(extras) == ObjectBrand::Error
    }

    /// Genuine primitive-wrapper data; guest properties cannot supply this slot.
    #[inline]
    pub(crate) fn boxed_primitive(&self, extras: &impl ExtrasRead) -> Option<Value> {
        self.rare(extras)?.boxed_primitive
    }

    pub(crate) fn set_boxed_primitive(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, value: Value) {
        self.rare_mut(extras, elements).boxed_primitive = Some(value);
    }

    /// A function's creation realm when it is not the main realm (`FunctionRecord::realm_override`).
    pub(crate) fn function_realm_override(&self, extras: &impl ExtrasRead) -> Option<Value> {
        self.rare(extras)?.function_realm
    }

    pub(crate) fn set_function_realm_override(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, realm: Value) {
        self.rare_mut(extras, elements).function_realm = Some(realm);
    }

    pub(crate) fn stack_data<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a StackData> {
        self.rare(extras)?.stack_data.as_deref()
    }

    /// The raw stack-data write; `Mutation::set_stack_data` routes it.
    pub(in crate::heap) fn set_stack_data(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, data: StackData) {
        self.rare_mut(extras, elements).stack_data = Some(Box::new(data));
    }

    #[inline]
    pub(crate) fn descriptor_hooks(&self, extras: &impl ExtrasRead) -> Option<DescriptorHooks> {
        self.rare(extras)?.descriptor_hooks
    }

    pub(crate) fn set_descriptor_hooks(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        hooks: DescriptorHooks,
    ) {
        self.rare_mut(extras, elements).descriptor_hooks = Some(hooks);
    }

    pub(crate) fn drop_descriptor_hooks(&mut self, extras: &mut ExtrasArena) {
        if let Some(rare) = self.rare_existing_mut(extras) {
            rare.descriptor_hooks = None;
        }
    }

}
