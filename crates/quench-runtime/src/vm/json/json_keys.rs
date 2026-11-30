//! Vm JSON: json keys.

use super::*;

impl Vm {
    /// SerializeJSONObject's K for an object the writer has no plan for: the replacer's
    /// property list, or the object's enumerable own string keys, whose gathering may run
    /// guest code (a Proxy's traps). The steady call stops here.
    pub(super) fn json_member_keys(
        &mut self,
        p: Option<&ResidualProgram>,
        object: Value,
        w: &mut JsonWriter,
    ) -> Result<super::super::object_keys::EnumerableKeys<Atom>, JsonStop> {
        if let Some(property_list) = &w.options.property_list {
            return Ok(property_list.iter().copied().collect());
        }
        let keys = self.json_enumerable_keys(p.ok_or(JsonStop::Plain)?, object)?;
        w.after_guest_code(self.json_epoch());
        Ok(keys)
    }

    pub(super) fn json_enumerable_keys(
        &mut self,
        p: &ResidualProgram,
        object: Value,
    ) -> Result<super::super::object_keys::EnumerableKeys<Atom>, JsError> {
        if let Some(keys) = self.shape_enumerable_keys(object) {
            return Ok(keys);
        }
        self.with_call_roots([object], |vm| {
            let keys = vm.object_own_keys(p, object)?;
            vm.with_call_roots([keys], |vm| {
                let length = vm
                    .heap
                    .array_elements(keys)
                    .map(|elements| elements.len())
                    .expect("OwnPropertyKeys projects an array");
                let mut names = super::super::object_keys::EnumerableKeys::new();
                for index in 0..length {
                    let key = vm
                        .heap
                        .array_elements(keys)
                        .map(|elements| elements.get(index).expect("rooted own-key projection"))
                        .expect("rooted own-key projection");
                    if !vm.heap.is_string(key) {
                        continue;
                    }
                    let current = vm.with_call_roots([key], |vm| -> Result<(), JsError> {
                        let descriptor = vm.object_get_own_property_descriptor(p, &[object, key])?;
                        if vm.descriptor_flag(descriptor, vm.runtime_atoms.enumerable)
                            && let Some(name) = vm.heap.string(key).cloned()
                        {
                            names.push(vm.intern_js_atom(&name));
                        }
                        Ok(())
                    });
                    current?;
                }
                Ok(names)
            })
        })
    }
}
