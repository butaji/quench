use quench_rows::SlotIndex;

use super::*;
use quench_edge::ShapeId;
mod retain;
mod table;
use retain::retain_entries;
use super::cache_dependents::{ClearOnRetire, hold_values};
use crate::code_dependencies::DependentCode;
#[quench_macros::test_visible]
pub(super) use table::MethodCacheTable;

/// Entries of a call site's inline method cache, most recent first; a site that sees more
/// moves to a megamorphic set.
pub(super) const METHOD_CACHE_WAYS: usize = 2;
/// The shape a method lookup on a receiver without object data compares: it matches no
/// recorded entry, the empty entry included.
const NON_OBJECT_RECEIVER_SHAPE: ShapeId = ShapeId::from_raw(u32::MAX - 1);

/// What a method refill's walk found: the data property `callee` on `owner`, the receiver
/// itself at `depth` 0 else the prototype `depth` links up.
struct MethodHolder {
    owner: Value,
    depth: u16,
    callee: Value,
}

impl Vm {
    pub(super) fn invalidate_method_caches(&mut self) {
        self.method.caches.borrow_mut().clear_all();
        self.method.megamorphic.borrow_mut().clear();
    }

    /// Drops the megamorphic sets that are empty or that no site reaches, and renumbers the kept
    /// ones: a set is reached through its site's index (`MethodCacheTable::megamorphic_index`),
    /// so the index of every kept set is rewritten here, since a drop shifts the sets after it.
    /// Sound because each site has at most one set and each set has one index, so the rewrite
    /// never moves another site's set.
    fn retain_megamorphic_sets(&mut self) {
        let mut caches = self.method.caches.borrow_mut();
        let mut sets = self.method.megamorphic.borrow_mut();
        let taken = std::mem::take(&mut *sets);
        for (index, set) in taken.into_iter().enumerate() {
            if caches.megamorphic_index(set.site) != Some(index) {
                continue;
            }
            if set.len == 0 {
                caches.set_megamorphic_index(set.site, None);
                continue;
            }
            caches.set_megamorphic_index(set.site, Some(sets.len()));
            sets.push(set);
        }
    }

    pub fn is_function(&self, value: Value) -> bool {
        self.heap.is_function_value(value)
            || matches!(
                self.heap.get(value),
                Some(Cell::Proxy {
                    kind: ProxyKind::Callable | ProxyKind::Constructor,
                    ..
                })
            )
    }

    /// Runs at garbage collection, never per operation.
    #[cold]
    #[quench_macros::test_visible]
    pub(super) fn retain_live_method_caches(&mut self) {
        let heap = &self.heap;
        for entries in self.method.caches.borrow_mut().recorded_mut() {
            let len = entries.len();
            retain_entries(heap, entries, len);
        }
        for set in self.method.megamorphic.borrow_mut().iter_mut() {
            set.len = retain_entries(heap, &mut set.entries, usize::from(set.len)) as u8;
        }
        self.retain_megamorphic_sets();
    }

    /// Runs on a cache miss only: a hit reads the recorded ways without recording.
    #[cold]
    #[quench_macros::test_visible]
    pub(super) fn record_method_cache(&mut self, site: usize, cache: MethodCache) {
        let mut caches = self.method.caches.borrow_mut();
        if let Some(index) = caches.megamorphic_index(site) {
            self.method.megamorphic.borrow_mut()[index].record(cache);
            return;
        }
        let entries = caches.ways_mut(site);
        // A way that is empty or whose chain changed is free: the site has not met more receivers than its ways hold.
        if let Some(free) = entries.iter().position(MethodCache::is_free) {
            entries[free] = cache;
            return;
        }
        if entries.iter().any(|entry| entry.records_same(&cache)) {
            entries.swap(0, 1);
            entries[0] = cache;
            return;
        }
        let mut set = MethodCacheSet {
            site,
            len: (METHOD_CACHE_WAYS + 1) as u8,
            entries: [EMPTY_METHOD_CACHE; crate::vm::tier_policy::POLYMORPHISM],
        };
        set.entries[..METHOD_CACHE_WAYS].clone_from_slice(entries);
        set.entries[METHOD_CACHE_WAYS] = cache;
        let mut sets = self.method.megamorphic.borrow_mut();
        caches.set_megamorphic_index(site, Some(sets.len()));
        sets.push(set);
    }
}

impl Vm {
    /// The data property `atom` of `receiver` that a method refill caches, found in one walk of
    /// its prototype chain: the holder that owns it, its depth, and the property's value. The walk runs no guest code,
    /// so the holder describes the chain as
    /// it was when the property was found. `None` for an accessor or a link a shape cannot
    /// answer; the caller then reads through `get_field_cached`.
    fn method_cache_lookup(&self, receiver: Value, atom: Atom) -> Option<MethodHolder> {
        let receiver_shape = self.object_data(receiver)?.shape();
        if self.shape_is_dictionary(receiver_shape) {
            return None;
        }
        let key = super::property_key::PropertyKey::string(atom);
        let mut owner = receiver;
        let mut depth = 0_u16;
        loop {
            self.heap.object_record(owner)?;
            let data = self.shape_property_lookup(owner, atom)?;
            if let Some(slot) = self.shape_slot(data.shape(), atom) {
                return self.method_cache_data_holder(owner, key, depth, data, slot);
            }
            if self.property_attributes(owner, key).is_some() {
                return None;
            }
            owner = data.proto();
            if owner.is_null() {
                return None;
            }
            depth = depth.checked_add(1)?;
        }
    }

    /// The data property at `slot` of `owner`, the holder a walk found at `depth`, with the
    /// property's value. `None` for an accessor or a slot past `u16`.
    fn method_cache_data_holder(
        &self,
        owner: Value,
        key: super::property_key::PropertyKey,
        depth: u16,
        data: &Object,
        slot: SlotIndex,
    ) -> Option<MethodHolder> {
        // The slot the shape resolved serves the attributes too, so it is not looked up again.
        if slot.index() > u16::MAX as usize
            || self
                .property_attributes_at(owner, key, Some(slot))
                .is_some_and(|attributes| attributes.accessor)
        {
            return None;
        }
        let value = self.heap.property_get(data, slot.index())?;
        if self.is_accessor_pair(data.shape(), value) {
            return None;
        }
        Some(MethodHolder {
            owner,
            depth,
            callee: value,
        })
    }
}

impl Vm {
    pub(super) fn resolve_method_site(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        site: usize,
        this: Value,
    ) -> Result<(Value, CallArguments, Option<CallTarget>), JsError> {
        let metadata = p.method_sites[site];
        let cache_site = self.method_cache_index(site);
        let start = metadata.argument_start as usize;
        let registers = &p.method_arguments[start..start + metadata.argument_count as usize];
        let arguments = CallArguments::from_values(
            registers.iter().map(|&register| self.read(frame, register)),
        );

        let key = self.method_receiver_key(this);
        let specialized = self.specialized && p.specialized;
        let cached_call = self.cached_method(cache_site, metadata.atom, key, this, specialized);
        if let Some((callee, target, _)) = cached_call {
            return Ok((callee, arguments, Some(target)));
        }

        let (callee, holder) =
            self.method_refill_read(p, this, metadata.atom, metadata.cache_site, specialized)?;
        if let Some(holder) = holder {
            self.record_method_refill(cache_site, key, (this, metadata.atom), holder);
        }
        Ok((callee, arguments, None))
    }

    pub(super) fn call_method_site_safe(
        &mut self,
        p: &ResidualProgram,
        frame: usize,
        site: usize,
        this: Value,
    ) -> Result<Value, JsError> {
        let (callee, arguments, target) = self.resolve_method_site(p, frame, site, this)?;
        self.call_value_with_target_from_frame(p, callee, this, arguments.as_slice(), target)
    }

    /// Records the method a refill read found on `holder`, when it is a callable target whose
    /// owner can hold a fact: the owner is marked (a prototype, or the receiver as an own
    /// constant), and the entry rests on the dependent of its values and of the chain between.
    fn record_method_refill(
        &mut self,
        cache_site: usize,
        (shape, proto): (ShapeId, Value),
        (this, atom): (Value, Atom),
        MethodHolder {
            owner,
            depth,
            callee,
        }: MethodHolder,
    ) {
        if !self.heap.is_function_value(callee) {
            return;
        }
        let Ok(target) = self.call_target(callee) else {
            return;
        };
        let Some(fact) = self.method_fact(owner, depth, proto, cache_site) else {
            return;
        };
        let cache_proto = if depth == 0 { this } else { proto };
        self.record_method_cache(
            cache_site,
            MethodCache {
                shape,
                atom,
                proto: cache_proto,
                callee,
                fact,
                target: Some(target),
            },
        );
    }

    /// The edge fact of a method `owner` holds at `depth` above a receiver whose prototype is
    /// `proto`: the owner is marked, and the entry rests on the dependent of the owner's shape
    /// values and of the chain of prototypes between (`MethodSites::dependent_of`). `None` where
    /// either cannot be held.
    fn method_fact(
        &mut self,
        owner: Value,
        depth: u16,
        proto: Value,
        site: usize,
    ) -> Option<MethodFact> {
        if depth == 0 {
            self.heap.mark_own_constant(owner)?;
        } else {
            self.heap.mark_prototype(owner);
        }
        let key = (self.heap.object(owner)?.exact_shape(), proto);
        let dependent = self.method.dependent_of(key)?;
        if let Some(between) = depth.checked_sub(1).filter(|between| *between > 0) {
            let between = u8::try_from(between).ok()?;
            if !self.hold_chain(proto, between, &dependent) {
                return None;
            }
        }
        self.method.note_site(key, site);
        Some(MethodFact {
            owner,
            depth,
            resting: Some(key),
        })
    }

    /// The callee a method site's miss reads, with the holder that caches it when one exists. A
    /// specialized site takes a single walk (`method_cache_lookup`), which yields the holder and
    /// the value together. The walk comes after `prepare_named_function_info_lookup`, which the
    /// read prepares first and which can change a function's shape. An accessor, a lookup the
    /// walk does not answer, and an unspecialized site take `get_field_cached` alone, uncached.
    fn method_refill_read(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        atom: Atom,
        cache: u16,
        specialized: bool,
    ) -> Result<(Value, Option<MethodHolder>), JsError> {
        if specialized {
            self.prepare_named_function_info_lookup(this, atom);
            if let Some(holder) = self.method_cache_lookup(this, atom) {
                return Ok((holder.callee, Some(holder)));
            }
        }
        Ok((self.get_field_cached(p, this, atom, cache)?, None))
    }

    /// The shape and prototype method caches key a lookup on `this` by: an object's own, else
    /// the key no entry serves (`NON_OBJECT_RECEIVER_SHAPE`).
    fn method_receiver_key(&self, this: Value) -> (ShapeId, Value) {
        self.object_data(this)
            .map(|object| (object.shape(), object.proto()))
            .unwrap_or((NON_OBJECT_RECEIVER_SHAPE, Value::UNDEFINED))
    }

    /// The method of `this` the caches of `cache_site` serve for `atom` under `key` (its shape and
    /// prototype), with its call target and the cache tier that served it (the inline ways, then
    /// the megamorphic set): the entry the caches hold, since a write that breaks it emptied it. `specialized` is
    /// whether the program and the VM use the caches at all.
    fn cached_method(
        &self,
        cache_site: usize,
        atom: Atom,
        (shape, proto): (ShapeId, Value),
        this: Value,
        specialized: bool,
    ) -> Option<(Value, CallTarget, usize)> {
        specialized.then_some(())?;
        let caches = self.method.caches.borrow();
        let sets = self.method.megamorphic.borrow();
        let serves = |entry: &MethodCache| entry.serves(shape, atom, proto, this);
        let inline = caches[cache_site]
            .iter()
            .enumerate()
            .find(|(_, entry)| serves(entry))
            .map(|(tier, entry)| (entry, tier));
        // The megamorphic set is the tier after the inline ways, read at the index its site
        // recorded when the set was made, so no scan over the sets.
        let megamorphic = || {
            caches
                .megamorphic_index(cache_site)
                .and_then(|index| sets.get(index))
                .and_then(|set| {
                    set.entries[..usize::from(set.len)]
                        .iter()
                        .find(|entry| serves(entry))
                })
                .map(|entry| (entry, METHOD_CACHE_WAYS))
        };
        let (entry, tier) = inline.or_else(megamorphic)?;
        // The receiver's own kind is tested by its shape: a shape answers the lookup only for
        // the kinds it was recorded on. The owner's values are retired at their write.
        self.shape_property_lookup(this, atom)?;
        (entry.fact.depth != 0 || this == entry.fact.owner).then_some(())?;
        Some((entry.callee, entry.target?, tier))
    }

    /// The method `atom` of `this` that method site `site` caches, loaded as `call_method_site_safe`
    /// loads it on a hit and without running guest code: `None` where the caches do not serve it.
    pub fn method_cache_load(
        &self,
        p: &ResidualProgram,
        site: usize,
        atom: Atom,
        this: Value,
    ) -> Option<Value> {
        let key = self.method_receiver_key(this);
        self.cached_method(
            self.method_cache_index(site),
            atom,
            key,
            this,
            self.specialized && p.specialized,
        )
        .map(|(callee, _, _)| callee)
    }
}

/// The key a method entry's fact rests on: the holder shape's values, and the receiver's prototype, which fixes
/// the chain of prototypes between it and the holder.
pub(super) type MethodKey = (ShapeId, Value);

impl MethodSites {
    /// The live dependent of `key`, subscribed at its first fill and again after a write retired it: it retires
    /// with the values of its holder shape, and with the chain its fill held (`Vm::hold_chain`). Its clear empties
    /// the entries resting on `key` at the sites that recorded them. `None` where the reader table is full.
    pub(super) fn dependent_of(&self, key: MethodKey) -> Option<Rc<ClearOnRetire>> {
        if let Some(dependent) = self.owners.borrow().get(&key).filter(|dependent| dependent.is_published()) {
            return Some(Rc::clone(dependent));
        }
        let (caches, megamorphic, resting) = (Rc::clone(&self.caches), Rc::clone(&self.megamorphic), Rc::clone(&self.resting));
        let dependent = ClearOnRetire::new(move || forget_resting_on(&caches, &megamorphic, &resting, key));
        if !hold_values(&dependent, key.0) {
            return None;
        }
        self.owners.borrow_mut().insert(key, Rc::clone(&dependent));
        Some(dependent)
    }

    /// Records that `site` holds an entry resting on `key`, once.
    pub(super) fn note_site(&self, key: MethodKey, site: usize) {
        let mut resting = self.resting.borrow_mut();
        let sites = resting.entry(key).or_default();
        if !sites.contains(&site) {
            sites.push(site);
        }
    }
}

/// Empties the entries resting on `key` at the sites that recorded one (`MethodSites::note_site`): the ways of each
/// site and its megamorphic set. The sites are taken, since the dependent of `key` retires once.
fn forget_resting_on(
    caches: &std::cell::RefCell<table::MethodCacheTable>,
    megamorphic: &std::cell::RefCell<Vec<MethodCacheSet>>,
    resting: &std::cell::RefCell<FxHashMap<MethodKey, Vec<usize>>>,
    key: MethodKey,
) {
    let sites = resting.borrow_mut().remove(&key).unwrap_or_default();
    let mut caches = caches.borrow_mut();
    let mut megamorphic = megamorphic.borrow_mut();
    for site in sites {
        if let Some(ways) = caches.recorded_ways_mut(site) {
            forget_resting(ways, key);
        }
        if let Some(set) = caches.megamorphic_index(site).and_then(|index| megamorphic.get_mut(index)) {
            let len = usize::from(set.len);
            forget_resting(&mut set.entries[..len], key);
        }
    }
}

/// Empties the entries of `entries` that rest on `key`.
fn forget_resting(entries: &mut [MethodCache], key: MethodKey) {
    for entry in entries.iter_mut().filter(|entry| entry.fact.rests_on(key)) {
        *entry = EMPTY_METHOD_CACHE;
    }
}

impl MethodCache {
    /// Whether the way can take a new entry: a write that breaks its fact has emptied it.
    fn is_free(&self) -> bool {
        self.target.is_none()
    }

    /// Whether this entry records the same lookup and callee as `other`.
    fn records_same(&self, other: &Self) -> bool {
        self.shape == other.shape
            && self.atom == other.atom
            && self.proto == other.proto
            && self.callee == other.callee
    }

    /// Whether this entry answers a lookup of `atom` on a receiver of `shape` whose prototype
    /// is `proto` (or that is itself the recorded prototype).
    #[inline(always)]
    fn serves(&self, shape: ShapeId, atom: Atom, proto: Value, this: Value) -> bool {
        self.shape == shape
            && self.atom == atom
            && (self.proto == proto || self.proto == this)
    }
}

impl MethodCacheSet {
    /// Records `cache` in the set on a miss: it replaces the entry it records the same, else
    /// takes a free way while the set has one.
    #[cold]
    fn record(&mut self, cache: MethodCache) {
        let len = usize::from(self.len);
        if let Some(entry) = self.entries[..len]
            .iter_mut()
            .find(|entry| entry.records_same(&cache))
        {
            *entry = cache;
        } else if let Some(entry) = self.entries[..len]
            .iter_mut()
            .find(|entry| entry.is_free())
        {
            *entry = cache;
        } else if len < crate::vm::tier_policy::POLYMORPHISM {
            self.entries[len] = cache;
            self.len += 1;
        }
    }
}
