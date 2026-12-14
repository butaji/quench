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

    /// Pushes `key`'s interned name onto `names` when `key` is an enumerable own property of
    /// `object`, the own-key step of `json_enumerable_keys`.
    fn push_enumerable_json_key(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        names: &mut super::super::object_keys::EnumerableKeys<Atom>,
    ) -> Result<(), JsError> {
        let descriptor = self.object_get_own_property_descriptor(p, &[object, key])?;
        if self.descriptor_flag(descriptor, self.atom.runtime.enumerable)
            && let Some(name) = self.heap.string(key).cloned()
        {
            names.push(self.intern_js_atom(&name));
        }
        Ok(())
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
                    .map(|elements| elements.len(self.heap.element_arena()))
                    .expect("OwnPropertyKeys projects an array");
                let mut names = super::super::object_keys::EnumerableKeys::new();
                for index in 0..length {
                    let key = vm
                        .heap
                        .array_elements(keys)
                        .map(|elements| elements.get(self.heap.element_arena(), index).expect("rooted own-key projection"))
                        .expect("rooted own-key projection");
                    if !vm.heap.is_string(key) {
                        continue;
                    }
                    let current = vm.with_call_roots([key], |vm| {
                        vm.push_enumerable_json_key(p, object, key, &mut names)
                    });
                    current?;
                }
                Ok(names)
            })
        })
    }
}
