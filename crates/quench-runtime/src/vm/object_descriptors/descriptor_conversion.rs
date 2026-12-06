//! object descriptor builtins: descriptor conversion.

use super::*;

impl Vm {
    /// ToPropertyDescriptor's fields' keys, in the order it reads them.
    pub(super) fn descriptor_field_atoms(&self) -> [Atom; DESCRIPTOR_FIELDS] {
        let atoms = self.atom_state.runtime_atoms;
        [
            atoms.enumerable,
            atoms.configurable,
            atoms.value,
            atoms.writable,
            atoms.get,
            atoms.set,
        ]
    }

    #[expect(
        clippy::wrong_self_convention,
        reason = "named for the spec abstract operation, which may run guest code"
    )]
    #[quench_macros::test_visible]
    pub(in crate::vm) fn to_property_descriptor(
        &mut self,
        p: &ResidualProgram,
        descriptor: Value,
    ) -> Result<PropertyDescriptorRecord, JsError> {
        if !self.is_object_like(descriptor) {
            return Err(self.type_error(p, "property descriptor is not an object".into()));
        }
        if let Some(fields) = self.laid_out_descriptor_fields(descriptor) {
            return self.descriptor_record(p, fields);
        }
        let keys = self.descriptor_field_atoms();
        // A descriptor whose fields, present or not, are all found without running code (an
        // object literal, nearly always) is read without rooting: nothing allocates.
        let mut plain = [None; DESCRIPTOR_FIELDS];
        if keys.iter().zip(&mut plain).all(|(&key, field)| {
            self.plain_property_lookup(descriptor, PropertyKey::string(key))
                .map(|found| *field = found)
                .is_some()
        }) {
            return self.descriptor_record(p, plain);
        }
        let descriptor_root = self.core.heap.root(descriptor);
        let mut field_roots = [None; DESCRIPTOR_FIELDS];
        let result = self.read_rooted_descriptor_fields(p, descriptor_root, keys, &mut field_roots);
        for root in [Some(descriptor_root)]
            .into_iter()
            .chain(field_roots)
            .flatten()
        {
            self.core.heap.release_root(root);
        }
        result
    }

    /// Reads each field of `keys` from the descriptor object rooted `descriptor_root`, rooting the
    /// present ones into `field_roots`, and makes the record of them. The getter is checked before
    /// `set` is read, which may run code.
    fn read_rooted_descriptor_fields(
        &mut self,
        p: &ResidualProgram,
        descriptor_root: crate::heap::RootId,
        keys: [Atom; DESCRIPTOR_FIELDS],
        field_roots: &mut [Option<crate::heap::RootId>; DESCRIPTOR_FIELDS],
    ) -> Result<PropertyDescriptorRecord, JsError> {
        for (index, key) in keys.into_iter().enumerate() {
            let descriptor = self.core.heap.root_value(descriptor_root).unwrap();
            let field = self.descriptor_field(p, descriptor, key)?;
            if key == self.atom_state.runtime_atoms.get {
                self.checked_accessor(p, field)?;
            }
            field_roots[index] = field.map(|value| self.core.heap.root(value));
        }
        let fields =
            field_roots.map(|root| root.map(|root| self.core.heap.root_value(root).unwrap()));
        self.descriptor_record(p, fields)
    }

    /// The fields of `descriptor` read through its shape's `DescriptorLayout`, or `None` when
    /// it is not an ordinary object whose prototype ends the chain, or its shapes have none.
    pub(super) fn laid_out_descriptor_fields(
        &mut self,
        descriptor: Value,
    ) -> Option<[Option<Value>; DESCRIPTOR_FIELDS]> {
        let plain = |object: &Object| {
            !object.is_module_namespace()
                && object.deferred_module().is_none()
                && !object.has_side_descriptors()
        };
        let data = self
            .heap
            .ordinary_object(descriptor)
            .filter(|data| plain(data))?;
        let shape = data.shape();
        let prototype = self
            .heap
            .ordinary_object(data.proto())
            .filter(|data| plain(data))?;
        if !prototype.proto().is_null() {
            return None;
        }
        let prototype_shape = prototype.shape();
        let layout = self.descriptor_layout_for(descriptor, shape, prototype_shape)?;
        let data = self.core.heap.ordinary_object(descriptor)?;
        let mut fields = [None; DESCRIPTOR_FIELDS];
        for (field, slot) in fields.iter_mut().zip(layout.slots) {
            if let Some(slot) = slot {
                *field = Some(self.core.heap.property_get(data, slot as usize)?);
            }
        }
        Some(fields)
    }

    /// The `DescriptorLayout` for the shapes of `descriptor` and its prototype: the cached layout
    /// when it is for these shapes, else a new one, which then becomes the cache.
    fn descriptor_layout_for(
        &mut self,
        descriptor: Value,
        shape: u32,
        prototype_shape: u32,
    ) -> Option<DescriptorLayout> {
        match self.shape_state.descriptor_layout {
            Some(layout) if layout.shape == shape && layout.prototype_shape == prototype_shape => {
                Some(layout)
            }
            _ => {
                let layout = self.descriptor_layout_of(descriptor, shape, prototype_shape)?;
                self.shape_state.descriptor_layout = Some(layout);
                Some(layout)
            }
        }
    }

    /// The `DescriptorLayout` of `descriptor`'s shape: `None` when a shape is a dictionary,
    /// a field is an own accessor, or the prototype names a field.
    pub(super) fn descriptor_layout_of(
        &self,
        descriptor: Value,
        shape: u32,
        prototype_shape: u32,
    ) -> Option<DescriptorLayout> {
        if self.shape_is_dictionary(shape) || self.shape_is_dictionary(prototype_shape) {
            return None;
        }
        let data = self.core.heap.ordinary_object(descriptor)?;
        let mut slots = [None; DESCRIPTOR_FIELDS];
        for (slot, atom) in slots.iter_mut().zip(self.descriptor_field_atoms()) {
            let key = PropertyKey::string(atom);
            match self.property_shape_slot(shape, key) {
                Some(own) => {
                    if self.shape_may_have_accessors(shape)
                        && self.slot_attributes(data, own)?.accessor
                    {
                        return None;
                    }
                    *slot = Some(u32::try_from(own).ok()?);
                }
                None if self.property_shape_slot(prototype_shape, key).is_some() => return None,
                None => {}
            }
        }
        Some(DescriptorLayout {
            shape,
            prototype_shape,
            slots,
        })
    }

    /// An accessor field that is absent, undefined or callable.
    pub(super) fn checked_accessor(
        &mut self,
        p: &ResidualProgram,
        field: Option<Value>,
    ) -> Result<(), JsError> {
        match field {
            Some(accessor) if !accessor.is_undefined() && !self.is_function(accessor) => {
                Err(self.type_error(p, "Accessor descriptor must be callable".into()))
            }
            _ => Ok(()),
        }
    }

    pub(in crate::vm) fn complete_property_descriptor(
        &mut self,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<Value, JsError> {
        let accessor = descriptor.has_accessor_fields();
        self.from_property_descriptor(PropertyDescriptorRecord {
            value: (!accessor).then_some(descriptor.value.unwrap_or(Value::UNDEFINED)),
            writable: (!accessor).then_some(descriptor.writable.unwrap_or(false)),
            enumerable: Some(descriptor.enumerable.unwrap_or(false)),
            configurable: Some(descriptor.configurable.unwrap_or(false)),
            getter: accessor.then_some(descriptor.getter.unwrap_or(Value::UNDEFINED)),
            setter: accessor.then_some(descriptor.setter.unwrap_or(Value::UNDEFINED)),
        })
    }

    #[expect(
        clippy::wrong_self_convention,
        reason = "named for the spec abstract operation (FromPropertyDescriptor), which allocates on the VM heap"
    )]
    #[quench_macros::test_visible]
    pub(in crate::vm) fn from_property_descriptor(
        &mut self,
        record: PropertyDescriptorRecord,
    ) -> Result<Value, JsError> {
        let record = super::super::property_definition::RootedPropertyDescriptor::new(
            &mut self.core.heap,
            record,
        );
        let prototype = self
            .realm
            .intrinsics
            .builtin_prototypes
            .get(&(self.core.realm.globals, Native::Object))
            .copied()
            .unwrap_or(self.prototypes.object_proto);
        let descriptor = self.core.heap.alloc_object(Self::empty_object(prototype));
        let descriptor = self.core.heap.root(descriptor);
        let outcome = self.write_descriptor_fields(&record, descriptor);
        self.core.heap.release_root(descriptor);
        record.release(&mut self.core.heap);
        outcome
    }

    /// Sets each present field of the rooted `record` as a property of the object rooted
    /// `descriptor`, in `from_property_descriptor`'s order, and returns that object.
    fn write_descriptor_fields(
        &mut self,
        record: &super::super::property_definition::RootedPropertyDescriptor,
        descriptor: crate::heap::RootId,
    ) -> Result<Value, JsError> {
        let fields = record.resolve(&self.core.heap);
        for (name, field) in [
            ("value", fields.value),
            ("writable", fields.writable.map(Self::integrity_bool)),
            ("get", fields.getter),
            ("set", fields.setter),
            ("enumerable", fields.enumerable.map(Self::integrity_bool)),
            (
                "configurable",
                fields.configurable.map(Self::integrity_bool),
            ),
        ] {
            if let Some(field) = field {
                let atom = self.intern_atom(name);
                let object = self.core.heap.root_value(descriptor).unwrap();
                self.set_property(object, atom, field)?;
            }
        }
        Ok(self.core.heap.root_value(descriptor).unwrap())
    }

    /// The keys and values of a complete descriptor's literal, in `from_property_descriptor`'s
    /// order: an accessor's `get` and `set`, or a data descriptor's `value` and `writable`, then
    /// `enumerable` and `configurable`.
    fn property_descriptor_literal(
        &self,
        value: Value,
        attributes: PropertyAttributes,
    ) -> ([Atom; 4], [Value; 4]) {
        let [enumerable, configurable] =
            [attributes.enumerable, attributes.configurable].map(Self::integrity_bool);
        let atoms = self.atom_state.runtime_atoms;
        if attributes.accessor {
            (
                [atoms.get, atoms.set, atoms.enumerable, atoms.configurable],
                [
                    attributes.getter.unwrap_or(Value::UNDEFINED),
                    attributes.setter.unwrap_or(Value::UNDEFINED),
                    enumerable,
                    configurable,
                ],
            )
        } else {
            (
                [
                    atoms.value,
                    atoms.writable,
                    atoms.enumerable,
                    atoms.configurable,
                ],
                [
                    value,
                    Self::integrity_bool(attributes.writable),
                    enumerable,
                    configurable,
                ],
            )
        }
    }

    /// FromPropertyDescriptor of a property's complete descriptor: a data or an accessor
    /// descriptor's four fields, in `from_property_descriptor`'s order, made in one allocation
    /// of their literal shape, as every one of them has the same keys.
    pub(super) fn property_descriptor_object(
        &mut self,
        value: Value,
        attributes: PropertyAttributes,
    ) -> Result<Value, JsError> {
        let (keys, values) = self.property_descriptor_literal(value, attributes);
        let shape = match self.shape_state.descriptor_shapes[usize::from(attributes.accessor)] {
            Some(shape) => shape,
            None => {
                let shape = self.literal_shape(&keys);
                self.shape_state.descriptor_shapes[usize::from(attributes.accessor)] = Some(shape);
                shape
            }
        };
        let prototype = self.realm_object_prototype(self.core.realm.globals);
        Ok(self
            .heap
            .alloc_object_with_properties(prototype, shape, &values))
    }

    pub(in crate::vm) fn descriptor_flag(&mut self, descriptor: Value, atom: Atom) -> bool {
        self.own_property(descriptor, atom)
            .is_some_and(|value| self.truthy(value))
    }
}
