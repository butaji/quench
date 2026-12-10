//! The per-site homes that lane private-name accesses last found: each site's environment,
//! home, private element and field shape, kept in a direct-mapped table.
use super::super::Value;

/// Direct-mapped entries: a power of two that holds the private-name sites a request runs
/// (a web `Request`'s and `Headers`' `#fields`) with few conflicts. Hono's query route meets
/// about a hundred such reads a request; 2^7 entries missed nearly half of them, 2^10 misses
/// under a tenth.
const PRIVATE_SITE_HOME_ENTRIES: usize = 1 << 10;

#[derive(Clone, Copy)]
struct SiteHome {
    site: usize,
    environment: Value,
    home: Value,
    element: Option<PrivateElement>,
    /// The shape of the object the site last accessed the private field of under `home`
    /// (`NO_SHAPE` for none), and the field's slot in it: a private field is a shape slot
    /// (`private_slots`), so an object of that shape holds it there. A define site holds the
    /// shape its add left the object in as `slot`. A compaction of the shape table drops
    /// both (`forget_shapes`).
    shape: u32,
    slot: u32,
    /// Whether `home` was its class's when `shape` was recorded, and the site's private name
    /// that class's own (`PrivateClasses::register`): while the name stays unique
    /// (`PrivateClasses::unique_name`), `home` is the site's for good, and so is `shape`'s
    /// answer under any environment.
    unique: bool,
}

/// `SiteHome::shape` of an entry that records no shape.
const NO_SHAPE: u32 = u32::MAX;

/// `SiteHome::slot` of a read site's shape that carries the brand of a private method or
/// accessor, not a field (`record_brand_shape`): the read answers the entry's element.
const BRAND_SLOT: u32 = u32::MAX;

/// A private name's method or accessor, which an object carrying its brand reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PrivateElement {
    /// A private method: the read's value.
    Method(Value),
    /// A private accessor's getter, which the read calls with the object.
    Getter(Value),
}

#[derive(Default)]
pub struct PrivateSiteHomes {
    entries: super::super::shape_memo::DirectMappedTable<SiteHome, PRIVATE_SITE_HOME_ENTRIES>,
}

impl PrivateSiteHomes {
    #[inline(always)]
    fn index(site: usize) -> usize {
        super::super::shape_memo::direct_mapped_index(site, PRIVATE_SITE_HOME_ENTRIES)
    }

    /// The home site `site` found for `environment`.
    #[inline(always)]
    pub(in crate::vm) fn home(&self, site: usize, environment: Value) -> Option<Value> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site && entry.environment == environment).then_some(entry.home)
    }

    pub(in crate::vm) fn record(&self, site: usize, environment: Value, home: Value) {
        let index = Self::index(site);
        // The element found under the same home stays (`element`).
        let kept = self
            .entries
            .get(index)
            .filter(|entry| entry.site == site && entry.home == home);
        let element = kept.and_then(|entry| entry.element);
        let (shape, slot, unique) = kept.map_or((NO_SHAPE, 0, false), |entry| {
            (entry.shape, entry.slot, entry.unique)
        });
        self.entries.set(
            index,
            SiteHome {
                site,
                environment,
                home,
                element,
                shape,
                slot,
                unique,
            },
        );
    }

    /// The private method or accessor site `site` found for its name under `home`
    /// (`record_element`).
    #[inline(always)]
    pub(in crate::vm) fn element(&self, site: usize, home: Value) -> Option<PrivateElement> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site && entry.home == home)
            .then_some(entry.element)
            .flatten()
    }

    /// Records the element site `site`'s name resolved to, for its entry under `home`.
    pub(in crate::vm) fn record_element(&self, site: usize, home: Value, element: PrivateElement) {
        let index = Self::index(site);
        if let Some(entry) = self.entries.get(index)
            && entry.site == site
            && entry.home == home
        {
            self.entries.set(
                index,
                SiteHome {
                    element: Some(element),
                    ..entry
                },
            );
        }
    }

    /// The slot of the private field site `site` reads, under the home it found for
    /// `environment`, in an object of `shape` (`record_field_slot`).
    #[inline(always)]
    pub(in crate::vm) fn field_slot(
        &self,
        site: usize,
        environment: Value,
        shape: u32,
    ) -> Option<usize> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site
            && entry.environment == environment
            && entry.shape == shape
            && entry.slot != BRAND_SLOT)
            .then_some(entry.slot as usize)
    }

    /// `field_slot` under any environment, for an entry recorded under its class's home
    /// (`SiteHome::unique`), which only a site whose private name stays unique may take
    /// (`PrivateClasses::unique_name`): the shape names the field's key with that home.
    #[inline(always)]
    pub fn unique_field_slot(&self, site: usize, shape: u32) -> Option<usize> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site && entry.shape == shape && entry.unique && entry.slot != BRAND_SLOT)
            .then_some(entry.slot as usize)
    }

    /// The private method or accessor site `site` reads of an object of `shape`, which
    /// carries its brand (`record_brand_shape`), under any environment: as `unique_field_slot`,
    /// only for a site whose home is one value for good.
    #[inline(always)]
    pub fn unique_element(&self, site: usize, shape: u32) -> Option<PrivateElement> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site && entry.shape == shape && entry.unique && entry.slot == BRAND_SLOT)
            .then_some(entry.element)
            .flatten()
    }

    /// Whether objects of `shape` carry the private name site `site` names, a field or a
    /// method's or accessor's brand (`record_field_slot`, `record_brand_shape`), under any
    /// environment: as `unique_field_slot`, only for a site whose home is one value for good.
    #[inline(always)]
    pub fn unique_carrier(&self, site: usize, shape: u32) -> bool {
        self.entries
            .get(Self::index(site))
            .is_some_and(|entry| entry.site == site && entry.shape == shape && entry.unique)
    }

    /// Records that objects of `shape`, a shape no dictionary edit changes, carry the brand
    /// of the private method or accessor site `site` names under `home`, its class's for a
    /// name that class owns (`PrivateClasses::register`): a read's answers the entry's element
    /// (`unique_element`), an `in`'s is true (`unique_carrier`).
    pub fn record_brand_shape(&self, site: usize, home: Value, shape: u32) {
        let index = Self::index(site);
        if let Some(entry) = self.entries.get(index)
            && entry.site == site
            && entry.home == home
        {
            self.entries.set(
                index,
                SiteHome {
                    shape,
                    slot: BRAND_SLOT,
                    unique: true,
                    ..entry
                },
            );
        }
    }

    /// The shape and slot site `site` recorded under the home it found for `environment`.
    pub(in crate::vm) fn field_entry(
        &self,
        site: usize,
        environment: Value,
    ) -> Option<(u32, usize)> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site
            && entry.environment == environment
            && entry.shape != NO_SHAPE
            && entry.slot != BRAND_SLOT)
            .then_some((entry.shape, entry.slot as usize))
    }

    /// Records that private field reads at `site` under `home` find the field at `slot` of
    /// an object of `shape`, a shape no dictionary edit changes; `unique` where `home` is its
    /// class's for a name that class owns (`PrivateClasses::register`, `SiteHome::unique`).
    pub fn record_field_slot(
        &self,
        site: usize,
        home: Value,
        shape: u32,
        slot: usize,
        unique: bool,
    ) {
        let index = Self::index(site);
        if let Some(entry) = self.entries.get(index)
            && entry.site == site
            && entry.home == home
            && let Ok(slot) = u32::try_from(slot)
        {
            self.entries.set(
                index,
                SiteHome {
                    shape,
                    slot,
                    unique,
                    ..entry
                },
            );
        }
    }

    /// The shape a private field define at `site` under `home` leaves an object of `shape`
    /// in (`record_define`).
    #[inline(always)]
    pub fn define_shape(&self, site: usize, home: Value, shape: u32) -> Option<u32> {
        let entry = self.entries.get(Self::index(site))?;
        (entry.site == site && entry.home == home && entry.shape == shape).then_some(entry.slot)
    }

    /// Records that a private field define at `site` under `home` takes an object of
    /// `shape` to `next`, both shapes no dictionary edit changes.
    pub fn record_define(&self, site: usize, home: Value, shape: u32, next: u32) {
        // A define site reads no environment: the home stands in for it, a live value.
        self.entries.set(
            Self::index(site),
            SiteHome {
                site,
                environment: home,
                home,
                element: None,
                shape,
                slot: next,
                unique: false,
            },
        );
    }

    #[inline]
    pub fn clear(&self) {
        self.entries.clear();
    }

    /// Drops every entry naming a value that `live` reports freed: its slot may name another
    /// cell from now on. Entries whose values all live stay valid across the collection.
    /// Every value the entries name (rooted by a minor collection under counts).
    pub(in crate::vm) fn for_each_value(&self, mut visit: impl FnMut(Value)) {
        for index in 0..PRIVATE_SITE_HOME_ENTRIES {
            let Some(entry) = self.entries.get(index) else {
                continue;
            };
            visit(entry.environment);
            visit(entry.home);
            if let Some(PrivateElement::Method(value) | PrivateElement::Getter(value)) =
                entry.element
            {
                visit(value);
            }
        }
    }

    /// Drops every recorded shape: the shape table was compacted, and its ids now name
    /// other shapes.
    pub(in crate::vm) fn forget_shapes(&self) {
        for index in 0..PRIVATE_SITE_HOME_ENTRIES {
            if let Some(entry) = self.entries.get(index) {
                self.entries.set(
                    index,
                    SiteHome {
                        shape: NO_SHAPE,
                        ..entry
                    },
                );
            }
        }
    }

    pub(in crate::vm) fn prune_dead(&self, live: impl Fn(Value) -> bool) {
        self.entries.retain(|entry| {
            let element = match entry.element {
                Some(PrivateElement::Method(value) | PrivateElement::Getter(value)) => Some(value),
                None => None,
            };
            live(entry.environment) && live(entry.home) && element.is_none_or(&live)
        });
    }
}
