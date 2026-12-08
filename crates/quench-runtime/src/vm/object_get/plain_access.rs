//! Vm object get: plain access.

use super::*;

impl Vm {
    /// `[[Get]]` of a string key along a chain of ordinary objects, decided by shape facts
    /// alone: the nearest data property's value, or `undefined` past the chain's end. `None`
    /// leaves accessors (lazy properties among them), exotic and namespace objects, Proxies
    /// and private, index, `length` or legacy function keys to the general path.
    #[inline]
    pub fn plain_named_get(&self, object: Value, atom: Atom) -> Option<Value> {
        if !self.plain_named_key(atom) {
            return None;
        }
        self.plain_property_get(object, PropertyKey::string(atom))
    }

    /// A global object binding's lookup where it runs no guest code: a present data
    /// property of the global object or its ordinary prototypes, or `Some(None)` for an
    /// absent name (`plain_property_lookup`). `None` for any lookup the shapes alone do not
    /// answer.
    pub fn plain_global_lookup(&self, atom: Atom) -> Option<Option<Value>> {
        if !self.plain_named_key(atom) {
            return None;
        }
        self.plain_property_lookup(self.realm.globals, PropertyKey::string(atom))
    }

    /// Whether `atom` names a property that ordinary shapes alone decide: no private, index,
    /// `length` or legacy function key.
    #[inline]
    pub(in crate::vm) fn plain_named_key(&self, atom: Atom) -> bool {
        const GENERAL_KEYS: u8 = AtomClass::PRIVATE
            | AtomClass::ARRAY_INDEX
            | AtomClass::TYPED_ARRAY_INDEX
            | AtomClass::RESTRICTED_FUNCTION_PROPERTY;
        atom != self.atom.length && !self.atom_class(atom).intersects(GENERAL_KEYS)
    }

    /// `[[Set]]` of a string key on its own receiver along a chain of extensible plain
    /// objects, decided by the shape facts `plain_named_get` reads: the nearest data
    /// property decides, and an absent key is added. `None` leaves accessors, read-only
    /// properties, side-table descriptors, exotic, namespace and non-extensible objects,
    /// Proxies and the keys `plain_named_key` refuses to the general path, which runs no
    /// guest code before reaching one.
    pub fn set_plain_named_property(
        &mut self,
        object: Value,
        atom: Atom,
        value: Value,
    ) -> Option<()> {
        if !self.plain_named_key(atom) {
            return None;
        }
        self.set_plain_key_property(object, atom, value, false)
    }

    /// `[[Get]]` of array index `index` along a chain of ordinary objects, which hold an index
    /// key as any other string key: its atom, found without spelling it
    /// (`lookup_array_index_atom`), read as `plain_property_lookup` reads a name. `None` for a
    /// chain through an exotic or arguments object, whose indices live outside the shape, an
    /// index no atom spells yet, or what that walk declines.
    pub(in crate::vm) fn plain_index_get(&mut self, object: Value, index: usize) -> Option<Value> {
        if !self.ordinary_index_chain(object) {
            return None;
        }
        self.plain_proved_get(
            object,
            PropertyKey::string(self.lookup_array_index_atom(index)?),
        )
    }

    /// `set_plain_named_property` of array index `index` on a chain `plain_index_get` reads.
    pub fn set_plain_index_property(
        &mut self,
        object: Value,
        index: usize,
        value: Value,
    ) -> Option<()> {
        if !self.ordinary_index_chain(object) {
            return None;
        }
        let atom = self.lookup_array_index_atom(index)?;
        self.set_plain_key_property(object, atom, value, false)
    }

    /// A keyed read of a symbol, or of a string naming an existing non-index atom, that the
    /// plain chain walk answers: what `get_index` returns for it before any lookup that can
    /// run guest code. `None` leaves the read to `get_index`.
    pub fn plain_keyed_get(&mut self, object: Value, key: Value) -> Option<Value> {
        if let Some(index) = key.as_int() {
            return self.plain_index_get(object, usize::try_from(index).ok()?);
        }
        if let Some(value) = self.plain_string_keyed_get(object, key) {
            return Some(value);
        }
        if self.heap.string(key).is_some() {
            return None;
        }
        match self.heap.symbol_data(key) {
            // A host-private symbol names only an own property, which the general path reads.
            Some(symbol) if symbol.kind != crate::heap::SymbolKind::HostPrivate => {
                match self.heap.array(object) {
                    // No proof records an array's shape; the walk reads it as ordinary.
                    Some(_) => self.plain_property_get(object, PropertyKey::symbol(key)),
                    None => self.plain_proved_get(object, PropertyKey::symbol(key)),
                }
            }
            _ => None,
        }
    }

    /// A symbol- or index-keyed read at lane site `site` (a record's address) of the own data
    /// slot its site entry names for `object`'s shape (`SymbolLoadProofs::site_own_slot`). An
    /// arguments object's indices are exotic whatever its shape says.
    #[inline(always)]
    pub fn site_keyed_own_read(&self, site: usize, object: Value, key: Value) -> Option<Value> {
        let data = self.heap.ordinary_object(object)?;
        let slot = self
            .proof
            .symbol_load
            .site_own_slot(site, data.layout_id(), key)?;
        if data.is_arguments_object() {
            return None;
        }
        // SAFETY: the entry copies a proof's own data slot of this shape.
        Some(unsafe { self.heap.property_get_unchecked(data, slot as usize) })
    }

    /// An array-index read of an ordinary object's own data slot that a proof already gave the
    /// index's atom on `object`'s layout (`plain_proved_get`'s own hit), whatever its chain
    /// holds: the atom is derived once and the slot recorded at lane site `site` for
    /// `site_keyed_own_read`. `None` leaves the read to the walks that prove it.
    pub fn proved_own_index_read(&self, site: usize, object: Value, key: Value) -> Option<Value> {
        let index = usize::try_from(key.as_int()?).ok()?;
        let data = self.heap.ordinary_object(object)?;
        if data.is_arguments_object() {
            return None;
        }
        let atom = self.lookup_array_index_atom(index)?;
        let word = self
            .proof
            .symbol_load
            .word(data.layout_id(), PropertyKey::string(atom).key32()?)
            .filter(|word| word.kind() == super::super::symbol_load_proof::KIND_OWN)?;
        let slot = word.slot();
        self.proof
            .symbol_load
            .set_site_own_slot(site, data.layout_id(), key, slot as u32);
        // SAFETY: the proof recorded this slot for an own data property of this layout's shape.
        Some(unsafe { self.heap.property_get_unchecked(data, slot) })
    }

    /// Records at lane site `site` the own slot a proof gives `key`, a symbol or an array
    /// index, on `object`'s shape, for `site_keyed_own_read`; nothing for any other key or
    /// answer.
    pub fn record_site_keyed_read(&self, site: usize, object: Value, key: Value) {
        let property = match key.as_int() {
            Some(index) => match usize::try_from(index)
                .ok()
                .and_then(|index| self.lookup_array_index_atom(index))
            {
                Some(atom) => PropertyKey::string(atom),
                None => return,
            },
            None if self.heap.is_symbol(key) => PropertyKey::symbol(key),
            None => return,
        };
        if let Some(data) = self.heap.ordinary_object(object) {
            self.proof
                .symbol_load
                .record_site_own_slot(site, data.layout_id(), key, property);
        }
    }

    /// `plain_named_get` with its walk proved (`plain_proved_get`), for callers that may record.
    #[inline]
    pub fn plain_named_load(&mut self, object: Value, atom: Atom) -> Option<Value> {
        if !self.plain_named_key(atom) {
            return None;
        }
        self.plain_proved_get(object, PropertyKey::string(atom))
    }

    /// `plain_named_get`'s chain walk for a key it admits, or any symbol key: symbols name
    /// no exotic, index or virtual property.
    #[inline]
    pub(super) fn plain_property_get(&self, object: Value, key: PropertyKey) -> Option<Value> {
        self.plain_property_lookup(object, key)
            .map(|found| found.unwrap_or(Value::UNDEFINED))
    }

    /// The chain walk of `plain_property_get`, telling an absent key (`Some(None)`) from a
    /// present one: `HasProperty` and `Get` together where neither can run guest code.
    /// `None` leaves both to the general path.
    #[inline]
    pub fn plain_property_lookup(&self, object: Value, key: PropertyKey) -> Option<Option<Value>> {
        let array_ordinary = self.array_ordinary_key(key);
        let mut current = object;
        loop {
            let data = self.plain_link(current, key, array_ordinary)?;
            if data.is_module_namespace() || data.deferred_module().is_some() {
                return None;
            }
            match self.plain_link_step(current, data, key) {
                ControlFlow::Break(answer) => return answer,
                ControlFlow::Continue(proto) => current = proto,
            }
        }
    }

    /// Whether an array is ordinary for `key`: any key but an index and `length`. A symbol, or a
    /// name such as `constructor`, is one `ArraySpeciesCreate` reads of every array a method copies.
    fn array_ordinary_key(&self, key: PropertyKey) -> bool {
        match key {
            PropertyKey::Symbol(_) => true,
            PropertyKey::String(atom) => {
                atom != self.atom.length && !self.atom_class(atom).contains(AtomClass::ARRAY_INDEX)
            }
            PropertyKey::Private(..) => false,
        }
    }

    /// One link of `plain_property_lookup`: its own slot answers `key` (`Break`), a shape that
    /// leaves it to the general path ends the lookup with `None`, and a link without it continues
    /// to its prototype (`Continue`), where a null prototype answers `undefined`.
    fn plain_link_step(
        &self,
        current: Value,
        data: &crate::heap::Object,
        key: PropertyKey,
    ) -> ControlFlow<Option<Option<Value>>, Value> {
        let shape = data.shape();
        if let Some(slot) = self.property_shape_slot(shape, key) {
            if self.shape_may_have_accessors(shape) {
                match self.slot_attributes(data, slot) {
                    Some(attributes) if !attributes.accessor => {}
                    _ => return ControlFlow::Break(None),
                }
            }
            return ControlFlow::Break(self.heap.property_get(data, slot).map(Some));
        }
        if data.has_side_descriptors() && self.descriptors.contains_key(&(current, key)) {
            return ControlFlow::Break(None);
        }
        let proto = data.proto();
        if proto.is_null() {
            return ControlFlow::Break(Some(None));
        }
        ControlFlow::Continue(proto)
    }
}
