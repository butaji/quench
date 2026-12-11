use super::*;
mod atoms;
mod retain;
mod table;
#[allow(unused_imports)]
pub use atoms::{AtomBits, MethodCacheAtoms};
use retain::{retain_entries, retain_other_atom, retain_unshadowed_entries};
#[quench_macros::test_visible]
pub(super) use table::MethodCacheTable;

/// Entries of a call site's inline method cache, most recent first; a site that sees more
/// moves to a megamorphic set.
pub(super) const METHOD_CACHE_WAYS: usize = 2;
/// The shape a method lookup on a receiver without object data compares: it matches no
/// recorded entry, the empty entry included.
const NON_OBJECT_RECEIVER_SHAPE: u32 = u32::MAX - 1;

/// What a method refill's walk found: the data property `callee` on `owner`, the receiver
/// itself at `depth` 0 else the prototype `depth` links up.
struct MethodHolder {
    owner: Value,
    depth: u16,
    callee: Value,
}

impl Vm {
    pub(super) fn invalidate_method_caches(&mut self) {
        self.clear_method_caches(1);
    }

    pub(super) fn clear_method_caches(&mut self, _reason: usize) {
        self.method.caches.clear_all();
        self.method.megamorphic.clear();
        self.method.cache_atoms.clear();
        self.method.cache_sites.clear();
    }

    /// Whether any method cache may name `atom`; `false` proves that none does.
    #[inline(always)]
    pub fn method_caches_may_name(&self, atom: Atom) -> bool {
        self.method.cache_atoms.contains(atom)
    }

    #[quench_macros::test_visible]
    pub(super) fn invalidate_method_caches_for_atom(&mut self, atom: Atom) {
        // Only the sites that recorded the atom can hold it: no scan of every site.
        if let Some(sites) = self.method.cache_sites.remove(&atom) {
            for site in sites {
                if let Some(entries) = self.method.caches.recorded_ways_mut(site as usize) {
                    let len = entries.len();
                    retain_other_atom(entries, len, atom);
                }
            }
        }
        for set in &mut self.method.megamorphic {
            set.len = retain_other_atom(&mut set.entries, usize::from(set.len), atom) as u8;
        }
        self.retain_megamorphic_sets();
    }

    /// Drops the megamorphic sets that are empty or that no site reaches, and renumbers the kept
    /// ones: a set is reached through its site's index (`MethodCacheTable::megamorphic_index`),
    /// so the index of every kept set is rewritten here, since a drop shifts the sets after it.
    /// Sound because each site has at most one set and each set has one index, so the rewrite
    /// never moves another site's set.
    fn retain_megamorphic_sets(&mut self) {
        let sets = std::mem::take(&mut self.method.megamorphic);
        for (index, set) in sets.into_iter().enumerate() {
            if self.method.caches.megamorphic_index(set.site) != Some(index) {
                continue;
            }
            if set.len == 0 {
                self.method.caches.set_megamorphic_index(set.site, None);
                continue;
            }
            self.method
                .caches
                .set_megamorphic_index(set.site, Some(self.method.megamorphic.len()));
            self.method.megamorphic.push(set);
        }
    }

    pub(super) fn invalidate_method_caches_for_prototype_add(&mut self, object: Value, atom: Atom) {
        let heap = &self.heap;
        for entries in self.method.caches.recorded_mut() {
            let len = entries.len();
            retain_unshadowed_entries(heap, entries, len, object, atom);
        }
        for set in &mut self.method.megamorphic {
            set.len = retain_unshadowed_entries(
                heap,
                &mut set.entries,
                usize::from(set.len),
                object,
                atom,
            ) as u8;
        }
        self.retain_megamorphic_sets();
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
        // Rebuilt with the entries, so dropped entries leave no stale sites behind.
        self.method.cache_sites.clear();
        for (site, entries) in self.method.caches.recorded_sites_mut() {
            let len = entries.len();
            retain_entries(heap, entries, len);
            for (index, entry) in entries.iter().enumerate() {
                if entry.atom != EMPTY_METHOD_CACHE.atom
                    && !entries[..index]
                        .iter()
                        .any(|other| other.atom == entry.atom)
                {
                    self.method
                        .cache_sites
                        .entry(entry.atom)
                        .or_default()
                        .push(site as u32);
                }
            }
        }
        for set in &mut self.method.megamorphic {
            set.len = retain_entries(heap, &mut set.entries, usize::from(set.len)) as u8;
        }
        self.retain_megamorphic_sets();
    }

    /// Runs on a cache miss only: a hit reads the recorded ways without recording.
    #[cold]
    #[quench_macros::test_visible]
    pub(super) fn record_method_cache(&mut self, site: usize, cache: MethodCache) {
        self.method.cache_atoms.name(cache.atom);
        if let Some(index) = self.method.caches.megamorphic_index(site) {
            return self.method.megamorphic[index].record(cache);
        }
        let entries = self.method.caches.ways_mut(site);
        if !entries.iter().any(|entry| entry.atom == cache.atom) {
            self.method
                .cache_sites
                .entry(cache.atom)
                .or_default()
                .push(site as u32);
        }
        // A way whose fact retired is free again: its owner changed, so the site has not
        // met more receivers than its ways hold.
        if let Some(retired) = entries.iter().position(|entry| entry.fact.retired()) {
            entries[retired] = cache;
            return;
        }
        if entries.iter().any(|entry| entry.records_same(&cache)) || entries[1].target.is_none() {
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
        self.method
            .caches
            .set_megamorphic_index(site, Some(self.method.megamorphic.len()));
        self.method.megamorphic.push(set);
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
        slot: usize,
    ) -> Option<MethodHolder> {
        // The slot the shape resolved serves the attributes too, so it is not looked up again.
        if slot > u16::MAX as usize
            || self
                .property_attributes_at(owner, key, Some(slot))
                .is_some_and(|attributes| attributes.accessor)
        {
            return None;
        }
        let value = self.heap.property_get(data, slot)?;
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
            registers.iter().map(|register| self.read(frame, *register)),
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
    /// constant) so a write to its values or a change of its layout retires the entry's watch.
    fn record_method_refill(
        &mut self,
        cache_site: usize,
        (shape, proto): (u32, Value),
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
        let Some(watch) = self.method_owner_watch(owner, depth) else {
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
                fact: MethodFact {
                    owner,
                    depth,
                    watch: Some(watch),
                },
                target: Some(target),
            },
        );
    }

    /// The watch on `owner`'s values and own layout, the holder at `depth` of a method read,
    /// marked first so its writes retire it; `None` where the reader table is full.
    fn method_owner_watch(
        &mut self,
        owner: Value,
        depth: u16,
    ) -> Option<crate::heap::PrototypeValueWatch> {
        if depth == 0 {
            self.heap.mark_own_constant(owner)?;
        } else {
            self.heap.mark_prototype(owner);
        }
        crate::heap::watch_prototype_values(self.heap.object(owner)?.exact_shape())
    }
}

impl Vm {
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
    fn method_receiver_key(&self, this: Value) -> (u32, Value) {
        self.object_data(this)
            .map(|object| (object.shape(), object.proto()))
            .unwrap_or((NON_OBJECT_RECEIVER_SHAPE, Value::UNDEFINED))
    }

    /// The method of `this` the caches of `cache_site` serve for `atom` under `key` (its shape and
    /// prototype), with its call target and the cache tier that served it (the inline ways, then
    /// the megamorphic set): the entry whose fact still holds. `specialized` is
    /// whether the program and the VM use the caches at all.
    fn cached_method(
        &self,
        cache_site: usize,
        atom: Atom,
        (shape, proto): (u32, Value),
        this: Value,
        specialized: bool,
    ) -> Option<(Value, CallTarget, usize)> {
        specialized.then_some(())?;
        let serves = |entry: &MethodCache| entry.serves(shape, atom, proto, this);
        let inline = self.method.caches[cache_site]
            .iter()
            .enumerate()
            .find(|(_, entry)| serves(entry))
            .map(|(tier, entry)| (entry, tier));
        // The megamorphic set is the tier after the inline ways, read at the index its site
        // recorded when the set was made, so no scan over the sets.
        let megamorphic = || {
            self.method
                .caches
                .megamorphic_index(cache_site)
                .and_then(|index| self.method.megamorphic.get(index))
                .and_then(|set| {
                    set.entries[..usize::from(set.len)]
                        .iter()
                        .find(|entry| serves(entry))
                })
                .map(|entry| (entry, METHOD_CACHE_WAYS))
        };
        let (entry, tier) = inline.or_else(megamorphic)?;
        // The receiver's own kind is tested by its shape: a shape answers the lookup only for
        // the kinds it was recorded on. The owner's values and layout are the entry's fact.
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

impl MethodCache {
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
    fn serves(&self, shape: u32, atom: Atom, proto: Value, this: Value) -> bool {
        self.shape == shape
            && self.atom == atom
            && (self.proto == proto || self.proto == this)
            && self.fact.holds()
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
            .find(|entry| entry.fact.retired())
        {
            *entry = cache;
        } else if len < crate::vm::tier_policy::POLYMORPHISM {
            self.entries[len] = cache;
            self.len += 1;
        }
    }
}
