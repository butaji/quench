//! The object's value-keyed map: its entries, their lookup, insertion, removal and iteration.

use super::*;

impl Object {
    #[inline]
    pub(crate) fn has_value_keys(&self, extras: &impl ExtrasRead) -> bool {
        self.rare(extras)
            .and_then(|rare| rare.value_keys.as_deref())
            .is_some_and(|map| !map.is_empty())
    }

    #[inline]
    pub(crate) fn value_key_get(&self, extras: &impl ExtrasRead, norm: NormalizedKey) -> Option<Value> {
        self.rare(extras)?.value_keys.as_deref()?.get(norm)
    }

    pub(crate) fn value_key_set(
        &mut self,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
        norm: NormalizedKey,
        key: Value,
        value: Value,
    ) -> bool {
        if value.is_undefined() || value.is_deleted() {
            if let Some(map) = self
                .rare_existing_mut(extras)
                .and_then(|rare| rare.value_keys.as_deref_mut())
            {
                map.remove(norm);
            }
            return false;
        }
        let rare = self.rare_mut(extras, elements);
        let map = rare.value_keys.get_or_insert_with(Box::default);
        let inserted = map.set(norm, key, value);
        inserted && map.should_rehash()
    }

    pub(crate) fn count_value_key_buckets(
        &self,
        extras: &impl ExtrasRead,
        max_key: usize,
        buckets: &mut [usize],
    ) {
        if let Some(map) = self.rare(extras).and_then(|rare| rare.value_keys.as_deref()) {
            map.count_positive_int_buckets(max_key, buckets);
        }
    }

    pub(crate) fn drain_value_keys_up_to(
        &mut self,
        extras: &mut ExtrasArena,
        limit: usize,
    ) -> Vec<(usize, Value)> {
        let Some(rare) = self.rare_existing_mut(extras) else {
            return Vec::new();
        };
        let Some(map) = rare.value_keys.as_deref_mut() else {
            return Vec::new();
        };
        let moved = map.drain_positive_ints_up_to(limit);
        if map.is_empty() {
            rare.value_keys = None;
        }
        moved
    }

    pub(crate) fn value_key_first(&self, extras: &impl ExtrasRead) -> Option<(Value, Value)> {
        self.rare(extras)?.value_keys.as_deref()?.first_live()
    }

    pub(crate) fn value_key_next(
        &self,
        extras: &impl ExtrasRead,
        norm: NormalizedKey,
    ) -> Result<Option<(Value, Value)>, ()> {
        let Some(map) = self
            .rare(extras)
            .and_then(|rare| rare.value_keys.as_deref())
        else {
            return Err(());
        };
        map.next_after(norm)
    }

}
