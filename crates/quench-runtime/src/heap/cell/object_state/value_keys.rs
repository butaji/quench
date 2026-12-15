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
    ) {
        if value.is_undefined() || value.is_deleted() {
            if let Some(map) = self
                .rare_existing_mut(extras)
                .and_then(|rare| rare.value_keys.as_deref_mut())
            {
                map.remove(norm);
            }
            return;
        }
        let rare = self.rare_mut(extras, elements);
        rare.value_keys
            .get_or_insert_with(Box::default)
            .set(norm, key, value);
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
