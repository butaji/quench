//! Arrays in deep equality: their length and non-index keys, the index walk with holes matching
//! holes (`arrayEquiv`), and partial mode's in-order matches (`partialArrayEquiv`).
use super::*;

impl Comparison {
    /// Two arrays: `right` is an array of a size that fits, then the non-index keys and the
    /// elements.
    pub(super) fn array_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        if !c.is_array_rooted(right)?
            || !self.sizes_fit(length(c, left, "length")?, length(c, right, "length")?)
        {
            return Ok(false);
        }
        let Some(keys) = self.non_index_keys(c, left, right)? else {
            return Ok(false);
        };
        self.key_check(c, left, right, Iteration::Array, Some(keys))
    }

    /// The element `index` of `array`, or `None` for a hole.
    fn element(
        c: &mut Context<'_>,
        array: RootId,
        index: usize,
    ) -> Result<Option<RootId>, RootedError> {
        let key = index_key(c, index);
        if !has_own(c, array, key)? {
            return Ok(None);
        }
        c.get_property_rooted(array, key).map(Some)
    }

    /// `objEquiv`'s array walk, holes matching holes.
    pub(super) fn array_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        for index in 0..length(c, left, "length")? as usize {
            match (
                Self::element(c, left, index)?,
                Self::element(c, right, index)?,
            ) {
                (Some(left_value), Some(right_value)) => {
                    if !self.equal(c, left_value, right_value)? {
                        return Ok(false);
                    }
                }
                (None, None) => return self.sparse_array_equivalent(c, left, right, index),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// `sparseArrayEquiv`: the remaining keys pairwise, from position `start`.
    fn sparse_array_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        start: usize,
    ) -> Result<bool, RootedError> {
        let left_keys = object_keys(c, left)?;
        let right_keys = object_keys(c, right)?;
        if left_keys.len() != right_keys.len() {
            return Ok(false);
        }
        for &key in right_keys.iter().skip(start) {
            if !has_own(c, left, key)? {
                return Ok(false);
            }
            let left_value = c.get_property_rooted(left, key)?;
            let right_value = c.get_property_rooted(right, key)?;
            if !self.equal(c, left_value, right_value)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `partialArrayEquiv`: `expected`'s elements occur in `actual` in order.
    pub(super) fn partial_array_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let left_length = length(c, left, "length")? as usize;
        let right_length = length(c, right, "length")? as usize;
        let mut position = 0;
        for index in 0..right_length {
            let Some(right_value) = Self::element(c, right, index)? else {
                return self.partial_sparse_array_equivalent(c, left, right, position, index);
            };
            loop {
                let Some(left_value) = Self::element(c, left, position)? else {
                    return self.partial_sparse_array_equivalent(c, left, right, position, index);
                };
                if self.equal(c, left_value, right_value)? {
                    break;
                }
                position += 1;
                if position + right_length > left_length + index {
                    return Ok(false);
                }
            }
            position += 1;
        }
        Ok(true)
    }

    /// `partialSparseArrayEquiv`: the remaining keys' values occur in order.
    fn partial_sparse_array_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        left_start: usize,
        right_start: usize,
    ) -> Result<bool, RootedError> {
        let left_keys: Vec<RootId> = object_keys(c, left)?.into_iter().skip(left_start).collect();
        let right_keys: Vec<RootId> = object_keys(c, right)?
            .into_iter()
            .skip(right_start)
            .collect();
        if left_keys.len() < right_keys.len() {
            return Ok(false);
        }
        let mut position = 0;
        for (index, &right_key) in right_keys.iter().enumerate() {
            let right_value = c.get_property_rooted(right, right_key)?;
            loop {
                let left_value = match left_keys.get(position) {
                    Some(&key) => c.get_property_rooted(left, key)?,
                    None => c.undefined(),
                };
                if self.equal(c, left_value, right_value)? {
                    break;
                }
                position += 1;
                if position + right_keys.len() > left_keys.len() + index {
                    return Ok(false);
                }
            }
            position += 1;
        }
        Ok(true)
    }
}
