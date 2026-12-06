//! Object static builtins: property definition.

use super::*;

impl Vm {
    pub(in crate::vm) fn descriptor_field(
        &mut self,
        p: &ResidualProgram,
        descriptor: Value,
        atom: Atom,
    ) -> Result<Option<Value>, JsError> {
        if let Some(found) = self.plain_property_lookup(descriptor, PropertyKey::string(atom)) {
            return Ok(found);
        }
        let descriptor_root = self.core.heap.root(descriptor);
        let result = (|| {
            let descriptor = self
                .core
                .heap
                .root_value(descriptor_root)
                .unwrap_or(descriptor);
            let key = self.atom_string(atom);
            let descriptor = self
                .core
                .heap
                .root_value(descriptor_root)
                .unwrap_or(descriptor);
            if !self.has_property(p, descriptor, key)? {
                return Ok(None);
            }
            let descriptor = self
                .core
                .heap
                .root_value(descriptor_root)
                .unwrap_or(descriptor);
            Ok(Some(self.get_property(p, descriptor, atom)?))
        })();
        self.core.heap.release_root(descriptor_root);
        result
    }

    pub(in crate::vm) fn same_value(&self, left: Value, right: Value) -> bool {
        if let Some(same) = crate::staged::builtins::concrete_same_number(left, right) {
            return same;
        }
        if let (Some(a), Some(b)) = (self.core.heap.string(left), self.core.heap.string(right)) {
            return a == b;
        }
        match (self.core.heap.get(left), self.core.heap.get(right)) {
            (Some(Cell::BigInt(a)), Some(Cell::BigInt(b))) => a == b,
            _ => left == right,
        }
    }

    pub(in crate::vm) fn ordered_shape(&self, data: &Object) -> Vec<(Atom, usize)> {
        let mut entries = self
            .shape_entries(data.shape())
            .filter_map(|(key, slot)| match key {
                PropertyKey::String(atom) => Some((atom, slot as usize)),
                PropertyKey::Symbol(_) | PropertyKey::Private(..) => None,
            })
            .collect::<Vec<_>>();
        if data.is_module_namespace() {
            entries.sort_by(|(left, _), (right, _)| {
                self.atom_value(*left).order(&self.atom_value(*right))
            });
            return entries;
        }
        // Shape entries are already in insertion order; only integer indices reorder. Each
        // key's index is read once: indices ascend ahead of the rest, which keep their order.
        if !entries
            .iter()
            .any(|(atom, _)| self.atom_class(*atom).contains(AtomClass::ARRAY_INDEX))
        {
            return entries;
        }
        entries.sort_by_cached_key(|(atom, _)| {
            let index = array_index(self.atom_name(*atom));
            (index.is_none(), index)
        });
        entries
    }

    pub(in crate::vm) fn object_define_property(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.define_property_from_descriptor(p, args, PropertyDefinitionKind::Object)
    }

    pub(in crate::vm) fn define_ordinary_property_key(
        &mut self,
        target: Value,
        key: PropertyKey,
        descriptor: PropertyDescriptorRecord,
    ) -> Result<bool, JsError> {
        let existing = self.existing_own_key_value(target, key);
        let current = self
            .property_attributes(target, key)
            .unwrap_or(DEFAULT_PROPERTY_ATTRIBUTES);
        let is_new = existing.is_none();
        let attributes = descriptor.fold_attributes(current, is_new);
        let descriptor_value = descriptor.value;
        let descriptor_accessor = descriptor.has_accessor_fields();
        let descriptor_data = descriptor.has_data_fields();
        let current_record = (!is_new).then(|| {
            PropertyDescriptorRecord::from_attributes(existing.unwrap_or(Value::UNDEFINED), current)
        });
        let extensible = self.key_extensible(target, key);
        if !descriptor.compatible_with(current_record, extensible, |a, b| self.same_value(a, b)) {
            return Ok(false);
        }
        let redefines = descriptor_value.is_some() || descriptor_accessor;
        self.reconfigure_if_changed(target, key, current, attributes, redefines);
        if descriptor_accessor {
            self.define_accessor_key(target, key, is_new, attributes)?;
            return Ok(true);
        }
        let value = descriptor_value.or(existing).unwrap_or(Value::UNDEFINED);
        if self.create_new_data_key(target, key, is_new, value, attributes)? {
            return Ok(true);
        }
        if is_new || descriptor_value.is_some() && (current.writable || current.configurable) {
            self.store_data_value(target, key, value, current, descriptor_data)?;
        }
        self.set_property_attributes(target, key, attributes);
        Ok(true)
    }

    /// The own value of `key` on `target` that a definition's descriptor replaces, or `None`
    /// when the key is absent (or private).
    fn existing_own_key_value(&self, target: Value, key: PropertyKey) -> Option<Value> {
        match key {
            PropertyKey::String(atom) => self.own_property(target, atom),
            PropertyKey::Symbol(symbol) => self.symbol_property(target, symbol),
            PropertyKey::Private(..) => None,
        }
    }

    /// Whether `target` may gain `key`: a host-private symbol key always may, else the target
    /// must be extensible.
    fn key_extensible(&self, target: Value, key: PropertyKey) -> bool {
        let host_private = key
            .symbol_value()
            .is_some_and(|symbol| self.is_host_private_symbol(symbol));
        host_private || self.object_data(target).is_some_and(Object::is_extensible)
    }

    /// Reconfigures the name of a configurable function `target` when its key is redefined
    /// with a value or accessor (`redefines`) or changed attributes.
    fn reconfigure_if_changed(
        &mut self,
        target: Value,
        key: PropertyKey,
        current: PropertyAttributes,
        attributes: PropertyAttributes,
        redefines: bool,
    ) {
        if current.configurable && (redefines || attributes != current) {
            self.reconfigure_function_name(target, key);
        }
    }

    /// Defines the accessor `key` on `target`: a new key the shape lacks takes its slot in one
    /// shape transition, else the slot is set and the attributes follow.
    fn define_accessor_key(
        &mut self,
        target: Value,
        key: PropertyKey,
        is_new: bool,
        attributes: PropertyAttributes,
    ) -> Result<(), JsError> {
        if is_new
            && !matches!(key, PropertyKey::Private(..))
            && let Some(shape) = self.object_data(target).map(Object::shape)
            && self.property_shape_slot(shape, key).is_none()
        {
            self.create_shape_accessor_property(target, key, attributes)?;
            return Ok(());
        }
        if is_new {
            self.set_shape_property(target, key, Value::UNDEFINED)?;
        }
        self.set_property_attributes(target, key, attributes);
        Ok(())
    }

    /// Adds a new data property `key` with `value` and `attributes` in one shape transition, as
    /// `set_shape_property` and `set_property_attributes` would leave it in two. `false` when
    /// the key is not new, is private, or the target is not an ordinary object.
    fn create_new_data_key(
        &mut self,
        target: Value,
        key: PropertyKey,
        is_new: bool,
        value: Value,
        attributes: PropertyAttributes,
    ) -> Result<bool, JsError> {
        if is_new
            && !matches!(key, PropertyKey::Private(..))
            && let Some(data) = DataAttributes::of(attributes)
            && self.object_data(target).is_some()
        {
            self.create_shape_data_property(target, key, value, data)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Stores `value` under `key`, first dropping the attributes an accessor or a read-only
    /// data property held when the descriptor is data (`descriptor_data`).
    fn store_data_value(
        &mut self,
        target: Value,
        key: PropertyKey,
        value: Value,
        current: PropertyAttributes,
        descriptor_data: bool,
    ) -> Result<(), JsError> {
        if (current.accessor || !current.writable && current.configurable) && descriptor_data {
            self.remove_property_attributes(target, key);
        }
        self.set_shape_property(target, key, value)
    }
}
