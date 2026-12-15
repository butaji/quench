use quench_rows::ShapeId;

use super::property_key::PropertyKey;
use super::*;
use crate::api::DescriptorFields;
use crate::bytecode::PropertyDefinitionMode;
use quench_edge::ShapeId;

/// The fields of a property descriptor object (ECMA-262 PropertyDescriptor's six).
const DESCRIPTOR_FIELDS: usize = 6;

/// Where an ordinary descriptor object of `shape`, whose prototype has `prototype_shape` and no
/// prototype of its own, finds each `descriptor_field_atoms` field: an own data property's slot,
/// or `None` where neither shape names the field. Shapes are immutable and hold their
/// attributes (dictionary shapes are left out), so the layout holds for every such object.
#[derive(Clone, Copy)]
pub(in crate::vm) struct DescriptorLayout {
    shape: ShapeId,
    prototype_shape: ShapeId,
    slots: [Option<u32>; DESCRIPTOR_FIELDS],
}

pub(super) enum TypedArrayIndexKey {
    NotCanonical,
    Invalid,
    Index(usize),
}

#[path = "object_descriptors/record.rs"]
mod record;

mod descriptor_conversion;
mod descriptor_lookup;
mod own_property_lookup;
mod proxy_descriptor;
mod typed_array_definition;

impl Vm {
    #[quench_macros::test_visible]
    pub(super) fn object_get_own_property_descriptor(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let target =
            self.box_object_or_type_error(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let source = self.heap.root(target);
        let input = self
            .heap
            .root(args.get(1).copied().unwrap_or(Value::UNDEFINED));
        let mut key_root = None;
        let outcome = (|| {
            let key = self.to_property_key(p, self.heap.root_value(input).unwrap())?;
            let key = self.heap.root(key);
            key_root = Some(key);
            let target = self.heap.root_value(source).unwrap();
            let key = self.heap.root_value(key).unwrap();
            if matches!(self.heap.get(target), Some(Cell::Proxy { .. })) {
                if self.is_host_private_symbol(key) {
                    return Ok(Value::UNDEFINED);
                }
                return self.proxy_own_property_descriptor(p, target, key);
            }
            match self.ordinary_get_own_property(p, target, key)? {
                Some((value, attributes)) => self.property_descriptor_object(value, attributes),
                None => Ok(Value::UNDEFINED),
            }
        })();
        for root in [Some(source), Some(input), key_root].into_iter().flatten() {
            self.heap.release_root(root);
        }
        outcome
    }

    #[quench_macros::test_visible]
    pub(super) fn object_get_own_property_descriptors(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source =
            self.box_object_or_type_error(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let source = self.heap.root(source);
        let result = self.object();
        let result = self.heap.root(result);
        let mut keys = Vec::new();
        let outcome = self.copy_own_descriptors(p, source, result, &mut keys);
        for root in keys.into_iter().chain([source, result]) {
            self.heap.release_root(root);
        }
        outcome
    }

    /// Defines on the object rooted `result` the own descriptor of each own key of the object rooted
    /// `source` that has one, in key order. The keys' roots are left in `keys` for the caller.
    fn copy_own_descriptors(
        &mut self,
        p: &ResidualProgram,
        source: crate::heap::RootId,
        result: crate::heap::RootId,
        keys: &mut Vec<crate::heap::RootId>,
    ) -> Result<Value, JsError> {
        *keys = self
            .object_own_key_values(p, self.heap.root_value(source).unwrap())?
            .into_iter()
            .map(|key| self.heap.root(key))
            .collect();
        for key in keys.iter() {
            let descriptor = self.object_get_own_property_descriptor(
                p,
                &[
                    self.heap.root_value(source).unwrap(),
                    self.heap.root_value(*key).unwrap(),
                ],
            )?;
            if descriptor.is_undefined() {
                continue;
            }
            self.define_property_or_throw(
                p,
                self.heap.root_value(result).unwrap(),
                self.heap.root_value(*key).unwrap(),
                DescriptorFields::<Value>::data(descriptor),
            )?;
        }
        Ok(self.heap.root_value(result).unwrap())
    }
}
