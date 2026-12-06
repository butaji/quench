//! Sets and Maps in deep equality (`setEquiv`, `mapEquiv`): each value or entry of `right` that
//! `left` lacks must match a distinct one of `left`'s, and loose primitives match their partners.
use super::*;

/// The value a Map holds under `key`, if it holds one.
fn map_item(c: &mut Context<'_>, map: RootId, key: RootId) -> Result<Option<RootId>, RootedError> {
    if !collection_has(c, map, key, "mapHas")? {
        return Ok(None);
    }
    call_primordial(c, "mapGet", map, &[key]).map(Some)
}

impl Comparison {
    /// Set and Map pairs: the same kind and sizes that fit, then the keys.
    pub(super) fn collection_start(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        iteration: Iteration,
        kind: BuiltinBrand,
    ) -> Result<bool, RootedError> {
        if !brand(c, right, kind)?
            || !self.sizes_fit(
                entries(c, left)?.len() as f64,
                entries(c, right)?.len() as f64,
            )
        {
            return Ok(false);
        }
        self.key_check(c, left, right, iteration, None)
    }

    /// `setEquiv`: `right`'s values missing from `left` must match distinct deep-equal ones.
    pub(super) fn set_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let Some(unmatched) = self.unmatched_set_values(c, left, right)? else {
            return Ok(false);
        };
        if unmatched.is_empty() {
            return Ok(true);
        }
        let candidates = self.set_candidates(c, left, right)?;
        self.match_distinct(c, &unmatched, &candidates, |this, c, expected, actual| {
            this.equal(c, actual, expected)
        })
    }

    /// The values of `right` that `left` lacks; `None` when one of them can never match.
    fn unmatched_set_values(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<Vec<RootId>>, RootedError> {
        let mut unmatched = Vec::new();
        for (value, _) in entries(c, right)? {
            if collection_has(c, left, value, "setHas")? {
                continue;
            }
            if !is_object(c, value)
                && (self.mode != Mode::Loose
                    || !self.set_might_have_loose_primitive(c, left, right, value)?)
            {
                return Ok(None);
            }
            unmatched.push(value);
        }
        Ok(Some(unmatched))
    }

    /// The values of `left` that could still match one of `right`'s unmatched values.
    fn set_candidates(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Vec<RootId>, RootedError> {
        let mut candidates = Vec::new();
        for (value, _) in entries(c, left)? {
            // In strict modes a primitive of `left` either is in `right` or is extra.
            if collection_has(c, right, value, "setHas")?
                || (self.mode != Mode::Loose && !is_object(c, value))
            {
                continue;
            }
            candidates.push(value);
        }
        Ok(candidates)
    }

    /// `mapEquiv`.
    pub(super) fn map_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let Some(unmatched) = self.unmatched_map_entries(c, left, right)? else {
            return Ok(false);
        };
        if unmatched.is_empty() {
            return Ok(true);
        }
        let candidates = self.map_candidates(c, left, right)?;
        self.match_distinct(
            c,
            &unmatched,
            &candidates,
            |this, c, (expected_key, expected_item), (actual_key, actual_item)| {
                Ok(this.equal(c, actual_key, expected_key)?
                    && this.equal(c, actual_item, expected_item)?)
            },
        )
    }

    /// The entries of `right` that `left` lacks; `None` when one of them can never match.
    fn unmatched_map_entries(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<Vec<(RootId, RootId)>>, RootedError> {
        let mut unmatched = Vec::new();
        for (key, item) in entries(c, right)? {
            if is_object(c, key) {
                unmatched.push((key, item));
                continue;
            }
            if self.left_item_equal(c, left, key, item)? {
                continue;
            }
            if self.mode != Mode::Loose
                || !self.map_might_have_loose_primitive(c, left, right, key, item)?
            {
                return Ok(None);
            }
            unmatched.push((key, item));
        }
        Ok(Some(unmatched))
    }

    /// The entries of `left` that could still match one of `right`'s unmatched entries.
    fn map_candidates(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Vec<(RootId, RootId)>, RootedError> {
        let mut candidates = Vec::new();
        for (key, item) in entries(c, left)? {
            if !is_object(c, key)
                && (self.mode != Mode::Loose || self.right_item_equal(c, right, key, item)?)
            {
                continue;
            }
            candidates.push((key, item));
        }
        Ok(candidates)
    }

    /// Whether `left` maps the primitive `key` to a value equal to `item`.
    fn left_item_equal(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        key: RootId,
        item: RootId,
    ) -> Result<bool, RootedError> {
        match map_item(c, left, key)? {
            Some(left_item) => self.equal(c, left_item, item),
            None => Ok(false),
        }
    }

    /// Whether `right` maps the primitive `key` to a value equal to `item`.
    fn right_item_equal(
        &mut self,
        c: &mut Context<'_>,
        right: RootId,
        key: RootId,
        item: RootId,
    ) -> Result<bool, RootedError> {
        match map_item(c, right, key)? {
            Some(right_item) => self.equal(c, item, right_item),
            None => Ok(false),
        }
    }

    /// Each of `expected` matches a distinct one of `actual`; outside partial mode every one
    /// of `actual` must be used, so the counts must agree.
    fn match_distinct<T: Copy>(
        &mut self,
        c: &mut Context<'_>,
        expected: &[T],
        actual: &[T],
        mut matches: impl FnMut(&mut Self, &mut Context<'_>, T, T) -> Result<bool, RootedError>,
    ) -> Result<bool, RootedError> {
        if expected.len() > actual.len()
            || (self.mode != Mode::Partial && expected.len() != actual.len())
        {
            return Ok(false);
        }
        let mut unused = actual.to_vec();
        for &wanted in expected {
            let mut matched = None;
            for (index, &candidate) in unused.iter().enumerate() {
                if matches(self, c, wanted, candidate)? {
                    matched = Some(index);
                    break;
                }
            }
            let Some(index) = matched else {
                return Ok(false);
            };
            unused.remove(index);
        }
        Ok(true)
    }

    /// `findLooseMatchingPrimitives`: `Some(answer)` when no loose match can exist (or one
    /// certainly might), `None` when `primitive`'s loose partner is `alternative`.
    fn loose_partner(
        c: &mut Context<'_>,
        primitive: RootId,
    ) -> Result<Result<RootId, bool>, RootedError> {
        Ok(match type_of(c, primitive) {
            ValueType::Undefined => Ok(c.null()),
            ValueType::Null => Ok(c.undefined()),
            ValueType::Symbol => Err(false),
            ValueType::String => Err(!c.to_number(primitive)?.is_nan()),
            ValueType::Number => Err(!is_nan(c, primitive)),
            _ => Err(true),
        })
    }

    /// `setMightHaveLoosePrim`.
    fn set_might_have_loose_primitive(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        primitive: RootId,
    ) -> Result<bool, RootedError> {
        match Self::loose_partner(c, primitive)? {
            Err(answer) => Ok(answer),
            Ok(partner) => Ok(!collection_has(c, right, partner, "setHas")?
                && collection_has(c, left, partner, "setHas")?),
        }
    }

    /// `mapMightHaveLoosePrim`.
    fn map_might_have_loose_primitive(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        primitive: RootId,
        item: RootId,
    ) -> Result<bool, RootedError> {
        let partner = match Self::loose_partner(c, primitive)? {
            Err(answer) => return Ok(answer),
            Ok(partner) => partner,
        };
        let Some(left_item) = map_item(c, left, partner)? else {
            return Ok(false);
        };
        Ok(self.equal(c, left_item, item)? && !collection_has(c, right, partner, "mapHas")?)
    }
}
