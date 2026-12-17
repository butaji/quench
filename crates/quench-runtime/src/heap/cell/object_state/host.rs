//! Host records an object carries: its raw JSON, external address, module namespace and bindings, and proxy form.

use super::*;

impl Object {
    pub(crate) fn is_raw_json(&self, extras: &impl ExtrasRead) -> bool {
        self.brand(extras) == ObjectBrand::RawJson
    }
    pub(crate) fn set_raw_json(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.rare_mut(extras, elements).brand = ObjectBrand::RawJson;
    }

    pub(crate) fn external_address(&self, extras: &impl ExtrasRead) -> Option<usize> {
        self.rare(extras)?.external_address
    }
    pub(crate) fn set_external_address(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, address: usize) {
        let extras = self.rare_mut(extras, elements);
        extras.external_address = Some(address);
        extras.structured_serialization = StructuredSerialization::Forbidden;
    }

    /// A namespace is exotic (`set_module_namespace`), so the flag in the object's own word
    /// rules out every other object without reading its extras.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn is_module_namespace(&self, extras: &impl ExtrasRead) -> bool {
        self.has_exotic_access() && self.brand(extras) == ObjectBrand::ModuleNamespace
    }
    /// A proxy's own object: the handler answers every access, so no shape a cache records
    /// may match it.
    pub(crate) fn proxy(proto: Value) -> Self {
        let mut object = Self::new(proto);
        object.set_aux(object.aux() | crate::value_vec::EXOTIC_ACCESS);
        object
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_namespace(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena) {
        self.rare_mut(extras, elements).brand = ObjectBrand::ModuleNamespace;
        self.set_aux(self.aux() | crate::value_vec::EXOTIC_ACCESS);
    }
    pub(crate) fn module_bindings<'a>(&'a self, extras: &'a impl ExtrasRead) -> &'a [(Atom, ProgramId, u16)] {
        self.rare(extras)
            .and_then(|rare| rare.module_bindings.as_deref())
            .map_or(&[], Vec::as_slice)
    }
    #[quench_macros::test_visible]
    pub(crate) fn set_module_bindings(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        bindings: Vec<(Atom, ProgramId, u16)>,
    ) {
        if bindings.is_empty() {
            if let Some(rare) = self.rare_existing_mut(extras) {
                rare.module_bindings = None;
            }
            return;
        }
        self.rare_mut(extras, elements).module_bindings = Some(Box::new(bindings));
    }
    #[inline]
    pub(crate) fn deferred_module<'a>(&'a self, extras: &'a impl ExtrasRead) -> Option<&'a crate::ModuleSource> {
        self.rare(extras)?.deferred_module.as_deref()
    }
    pub(crate) fn set_deferred_module(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        module: Option<crate::ModuleSource>,
    ) {
        match module {
            Some(module) => self.rare_mut(extras, elements).deferred_module = Some(Box::new(module)),
            None => {
                if let Some(rare) = self.rare_existing_mut(extras) {
                    rare.deferred_module = None;
                }
            }
        }
    }
    pub(crate) fn allocated_extra_bytes(&self, extras: &impl ExtrasRead) -> usize {
        self.extras(extras)
            .map_or(0, |_| std::mem::size_of::<ExtrasRecord>())
            + self.rare(extras).map_or(0, RareExtras::allocated_bytes)
    }

    pub(crate) fn module_binding(&self, extras: &impl ExtrasRead, atom: Atom) -> Option<(ProgramId, u16)> {
        self.module_bindings(extras)
            .iter()
            .find_map(|(name, program, slot)| (*name == atom).then_some((*program, *slot)))
    }

}
