//! The receiver half of `[[Set]]` when the receiver is a Proxy: the data property is written
//! through the Proxy's own descriptor operations.

use super::*;

impl Vm {
    pub(in crate::vm) fn set_receiver_proxy_data_property(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        property: PropertyKey,
        value: Value,
    ) -> Result<bool, JsError> {
        let key = match property {
            PropertyKey::String(atom) => self.core.heap.alloc_string(self.atom_value(atom)),
            PropertyKey::Symbol(key) => key,
            PropertyKey::Private(..) => {
                unreachable!("private keys cannot reach Proxy DefineOwnProperty")
            }
        };
        let receiver = self.core.heap.root(receiver);
        let key = self.core.heap.root(key);
        let value = self.core.heap.root(value);
        let outcome = (|| {
            let current = self.object_get_own_property_descriptor(
                p,
                &[
                    self.core.heap.root_value(receiver).unwrap(),
                    self.core.heap.root_value(key).unwrap(),
                ],
            )?;
            let Some(descriptor) = self.receiver_proxy_descriptor(p, current, value)? else {
                return Ok(false);
            };
            self.define_own_property_record(
                p,
                self.core.heap.root_value(receiver).unwrap(),
                self.core.heap.root_value(key).unwrap(),
                descriptor,
            )
        })();
        for root in [receiver, key, value] {
            self.core.heap.release_root(root);
        }
        outcome
    }

    /// The descriptor `set_receiver_proxy_data_property` defines with the rooted `value` over the
    /// receiver's own descriptor `current`: the value alone for an absent property, or for an
    /// existing writable data property. `None` where that existing property refuses the write.
    pub(super) fn receiver_proxy_descriptor(
        &mut self,
        p: &ResidualProgram,
        current: Value,
        value: crate::heap::RootId,
    ) -> Result<Option<crate::vm::object_descriptors::PropertyDescriptorRecord>, JsError> {
        if current.is_undefined() {
            return Ok(Some(
                crate::vm::object_descriptors::PropertyDescriptorRecord::data(
                    self.core.heap.root_value(value).unwrap(),
                ),
            ));
        }
        if self
            .descriptor_field(p, current, self.atom_state.runtime_atoms.get)?
            .is_some()
            || self
                .descriptor_field(p, current, self.atom_state.runtime_atoms.set)?
                .is_some()
            || !self.descriptor_flag(current, self.atom_state.runtime_atoms.writable)
        {
            return Ok(None);
        }
        Ok(Some(
            crate::vm::object_descriptors::PropertyDescriptorRecord::value(
                self.core.heap.root_value(value).unwrap(),
            ),
        ))
    }
}
