//! The per-site field cache set: its paired entries and polymorphic recorded entries.

use super::*;

impl FieldCacheSet {
    pub(super) fn with_pair(first: FieldCache, second: FieldCache) -> Self {
        let mut entries = [EMPTY_CACHE; crate::vm::tier_policy::POLYMORPHISM];
        entries[0] = first;
        entries[1] = second;
        Self {
            len: FIELD_SITE_PAIR as u8,
            holds_own: first.holder == NO_FIELD_HOLDER || second.holder == NO_FIELD_HOLDER,
            entries,
            overflow: None,
        }
    }
    /// The inline entries recorded so far. A walk of `len` entries without a slice bound,
    /// which would add a panic call to every lane read that inlines it.
    #[inline(always)]
    pub(in crate::vm) fn recorded(&self) -> impl Iterator<Item = &FieldCache> {
        self.entries.iter().take(usize::from(self.len))
    }
    #[quench_macros::test_visible]
    #[inline(always)]
    pub(in crate::vm) fn get(&self, receiver: u32, holder: u32) -> Option<FieldCache> {
        let key = field_cache_key(receiver, holder);
        if let Some(entries) = &self.overflow {
            return entries.get(&key).copied();
        }
        self.recorded()
            .find(|entry| entry.receiver == receiver && entry.holder == holder)
            .copied()
    }
    pub(super) fn insert(&mut self, cache: FieldCache) {
        self.holds_own |= cache.holder == NO_FIELD_HOLDER;
        let key = field_cache_key(cache.receiver, cache.holder);
        if let Some(entries) = &mut self.overflow {
            let room = entries.len() < FIELD_MEGAMORPHIC_LIMIT;
            match entries.entry(key) {
                std::collections::hash_map::Entry::Occupied(mut slot) => {
                    slot.insert(cache);
                }
                std::collections::hash_map::Entry::Vacant(slot) if room => {
                    slot.insert(cache);
                }
                std::collections::hash_map::Entry::Vacant(_) => {}
            }
            return;
        }
        if let Some(entry) = self.entries[..usize::from(self.len)]
            .iter_mut()
            .find(|entry| entry.receiver == cache.receiver && entry.holder == cache.holder)
        {
            *entry = cache;
        } else if usize::from(self.len) < crate::vm::tier_policy::POLYMORPHISM {
            self.entries[usize::from(self.len)] = cache;
            self.len += 1;
        } else {
            let mut entries = FxHashMap::default();
            entries.extend(
                self.entries
                    .iter()
                    .map(|entry| (field_cache_key(entry.receiver, entry.holder), *entry)),
            );
            entries.insert(key, cache);
            self.overflow = Some(Box::new(entries));
        }
    }
    #[cfg(any(feature = "profile-memory", test))]
    pub(in crate::vm) fn len(&self) -> usize {
        self.overflow
            .as_ref()
            .map_or_else(|| usize::from(self.len), |entries| entries.len())
    }
}
