//! Private elements as ordinary shape slots. A private field of brand `(home, name)` is the
//! object's property under `PropertyKey::Private(home, name)`, added by a shape transition as
//! a public field is, so the shapes, slot storage, lookup memos and collector serve private
//! and public names alike. A private method or accessor brands the object with a slot under
//! the brand's name marked by `BRAND_ONLY` (its function lives with the class, not the
//! object), which no field read finds. Private keys appear in no key list: every key walk
//! takes string and symbol keys only, and integrity levels change those alone.

use quench_rows::SlotIndex;
use super::property_key::PropertyKey;
use super::{AddAttributes, Atom, DataAttributes, FieldCache, ResidualProgram, Value, Vm};
use crate::heap::PrivateBrand;
use quench_edge::ShapeId;

/// The TypeErrors of invalid private-name access over the slots this module stores.
#[path = "private_refusals.rs"]
pub(crate) mod refusals;

/// The bit of a private key's name that marks a brand-only entry (a private method or
/// accessor the object carries); atoms stay below it.
const BRAND_ONLY: u32 = 1 << 31;

/// The attributes of a private slot: never observable, so the defaults, which keep a
/// shape's all-default fact for its public slots.
const PRIVATE_ATTRIBUTES: DataAttributes = super::DEFAULT_DATA_ATTRIBUTES;

/// The key of the private field `brand` names.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn private_field_key(brand: PrivateBrand) -> PropertyKey {
    PropertyKey::private(brand.home, brand.name)
}

/// The key of the brand-only entry of private method or accessor `brand`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn private_brand_key(brand: PrivateBrand) -> PropertyKey {
    PropertyKey::private(brand.home, Atom::from_raw(brand.name.raw() | BRAND_ONLY))
}

impl Vm {
    /// The slot of `object`'s private field `brand`.
    #[inline]
    pub fn private_field_slot(&self, object: Value, brand: PrivateBrand) -> Option<SlotIndex> {
        let data = self.object_data(object)?;
        self.property_shape_slot(data.shape(), private_field_key(brand))
    }

    /// `object`'s private field `brand`; `None` for an object without one (a private
    /// method's or accessor's brand included).
    #[inline]
    pub fn private_field(&self, object: Value, brand: PrivateBrand) -> Option<Value> {
        let data = self.object_data(object)?;
        let slot = self.property_shape_slot(data.shape(), private_field_key(brand))?;
        self.heap.property_get(data, slot.index())
    }

    /// The private field `atom` of `object` a `GetField` record's hint names (`FieldCache::own`):
    /// the receiver's shape is the hint's and the name belongs to a class evaluated once, so the
    /// shape's key proves the brand. `None` sends the read on to the site's entries.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn hinted_private_field(&self, hint: FieldCache, object: Value, atom: Atom) -> Option<Value> {
        let data = self.object_data(object)?;
        if data.shape().raw() != hint.receiver || !self.private.classes.unique_name(atom) {
            return None;
        }
        self.heap.property_get(data, hint.slot.index())
    }

    /// Defines each private field of `fields` under `home` on `object`, all or none: `false`,
    /// nothing written, unless `object` may gain private elements and carries none of them, as
    /// a fresh receiver of an initializing body does (an add then made again would throw).
    pub fn define_private_fields(&mut self, object: Value, home: Value, fields: &[(Atom, Value)]) -> bool {
        let fresh = self.object_data(object).is_some_and(|data| self.private_element_addable(data))
            && fields.iter().all(|&(name, _)| !self.has_private_name(object, PrivateBrand { home, name }));
        fresh && fields.iter().all(|&(atom, value)| self.defined_private_field(object, home, atom, value))
    }

    /// Whether `object` carries private name `brand`, a field or a method's or accessor's.
    pub fn has_private_name(&self, object: Value, brand: PrivateBrand) -> bool {
        self.object_data(object).is_some_and(|data| {
            self.property_shape_slot(data.shape(), private_field_key(brand))
                .is_some()
                || self
                    .property_shape_slot(data.shape(), private_brand_key(brand))
                    .is_some()
        })
    }

    /// Stores `value` in `object`'s existing private field `brand`: false for an object
    /// without one.
    pub(super) fn set_private_field(
        &mut self,
        object: Value,
        brand: PrivateBrand,
        value: Value,
    ) -> bool {
        let Some(slot) = self.private_field_slot(object, brand) else {
            return false;
        };
        self.heap.property_set(object, slot.index(), value);
        true
    }

    /// Adds private field `brand` to `object` with `value`: false when it has it already.
    /// Private elements ignore extensibility and integrity levels, which the caller applies
    /// as its host asks (`Vm::private_element_addable`).
    pub(super) fn add_private_field(
        &mut self,
        object: Value,
        brand: PrivateBrand,
        value: Value,
    ) -> bool {
        self.add_private_slot(object, private_field_key(brand), value)
    }

    /// Brands `object`, which `has_private_name` found without `brand`, with private method or accessor `brand`.
    pub(super) fn add_private_name(&mut self, object: Value, brand: PrivateBrand) {
        if let Some(data) = self.object_data(object) {
            self.append_private_slot(
                object,
                data.shape(),
                private_brand_key(brand),
                Value::UNDEFINED,
            );
        }
    }

    fn add_private_slot(&mut self, object: Value, key: PropertyKey, value: Value) -> bool {
        let Some(shape) = self.object_data(object).map(|data| data.shape()) else {
            return false;
        };
        if self.property_shape_slot(shape, key).is_some() {
            return false;
        }
        self.append_private_slot(object, shape, key, value);
        true
    }

    /// Adds private `key` with `value` to `object` of `shape`, which lacks it.
    pub(in crate::vm) fn append_private_slot(&mut self, object: Value, shape: ShapeId, key: PropertyKey, value: Value) {
        let (next, slot) = self.transition_slot_shape(shape, key, AddAttributes::data(PRIVATE_ATTRIBUTES));
        self.heap.record_property_add_at(object, slot, value, next);
    }

    /// The slot of `object`'s private field `atom` at private-name site `site` of `function`,
    /// run in a frame or not (`frame`) and capturing from `environment`: the site's last shape
    /// and slot under the home that environment finds (`PrivateSiteHomes::field_slot`), else
    /// the brand (`Vm::site_private_brand`) and the shape's slot, recorded for the site. `None`
    /// for an object without the field, a private method's or accessor's brand included.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn site_private_field_slot(
        &mut self,
        code: &ResidualProgram,
        site: usize,
        scope: (Value, u32, bool),
        object: Value,
        atom: Atom,
    ) -> Option<SlotIndex> {
        let shape = self.object_data(object)?.shape();
        // A site whose name belongs to a class evaluated once answers from the shape alone.
        if self.private.classes.unique_name(atom)
            && let Some(slot) = self.private.site_homes.unique_field_slot(site, shape)
        {
            return Some(slot);
        }
        if let Some(slot) = self.private.site_homes.field_slot(site, scope.0, shape) {
            return Some(slot);
        }
        self.site_private_field_slot_miss(code, site, scope, object, shape, atom)
    }

    #[inline(never)]
    fn site_private_field_slot_miss(
        &mut self,
        code: &ResidualProgram,
        site: usize,
        (environment, function, frame): (Value, u32, bool),
        object: Value,
        shape: ShapeId,
        atom: Atom,
    ) -> Option<SlotIndex> {
        let brand = self.site_private_brand(code, site, environment, function, frame, atom)?;
        let slot = self.private_field_slot(object, brand)?;
        if self.private_shape_cacheable(shape) {
            let unique = self.private.classes.register(atom, brand.home);
            self.private
                .site_homes
                .record_field_slot(site, brand.home, shape, slot, unique);
        }
        Some(slot)
    }

    /// `site_private_field_slot`'s value.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn site_private_field(
        &mut self,
        code: &ResidualProgram,
        site: usize,
        scope: (Value, u32, bool),
        object: Value,
        atom: Atom,
    ) -> Option<Value> {
        let slot = self.site_private_field_slot(code, site, scope, object, atom)?;
        self.heap.property_get(self.object_data(object)?, slot.index())
    }

    /// Whether a site may record `shape` for a private slot: a shape no edit in place
    /// changes, so its slots stay.
    pub fn private_shape_cacheable(&self, shape: ShapeId) -> bool {
        !self.shape_is_dictionary(shape) && !self.owned_shape_edits_in_place(shape)
    }

    /// The own-field entry (`FieldCache::own`) of the private field site `site` read last
    /// under the home `environment` finds: a call memo's step (`MemoLeaf`), which holds while
    /// the memo's callee, and so its environment and home, does.
    pub fn site_private_field_entry(&self, site: usize, environment: Value) -> Option<FieldCache> {
        let (shape, slot) = self.private.site_homes.field_entry(site, environment)?;
        (slot.index() < super::object::FIELD_CACHE_SLOT_CAPACITY).then(|| FieldCache::own(shape, slot))
    }

    /// The private names `object` carries, each once, fields and methods alike.
    pub(super) fn private_names(&self, object: Value) -> Vec<PrivateBrand> {
        let Some(data) = self.object_data(object) else {
            return Vec::new();
        };
        let mut brands = Vec::new();
        for key in self.shape_keys(data.shape()) {
            if let PropertyKey::Private(home, name) = key {
                let brand = PrivateBrand {
                    home,
                    name: Atom::from_raw(name.raw() & !BRAND_ONLY),
                };
                if !brands.contains(&brand) {
                    brands.push(brand);
                }
            }
        }
        brands
    }
}
