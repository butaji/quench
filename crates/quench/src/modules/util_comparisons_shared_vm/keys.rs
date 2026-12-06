//! Keys in deep equality: the enumerable own keys and symbols a pair must share (`keyCheck`),
//! the values under them (`objEquiv`), and the cycle guard around the members.
use super::*;

/// Whether `right` has no members of the kind `iteration` walks.
fn holds_nothing(
    c: &mut Context<'_>,
    right: RootId,
    iteration: Iteration,
) -> Result<bool, RootedError> {
    Ok(match iteration {
        Iteration::None => true,
        Iteration::Array => length(c, right, "length")? == 0.0,
        Iteration::Set | Iteration::Map => entries(c, right)?.is_empty(),
    })
}

/// Partial mode: `right`'s enumerable own symbols, each of which `left` has enumerable too.
fn partial_symbols_extend(
    c: &mut Context<'_>,
    left: RootId,
    right: RootId,
    keys: &mut Vec<RootId>,
) -> Result<bool, RootedError> {
    for key in own_symbols(c, right)? {
        if has_enumerable(c, right, key)? {
            if !has_enumerable(c, left, key)? {
                return Ok(false);
            }
            keys.push(key);
        }
    }
    Ok(true)
}

impl Comparison {
    /// `isEnumerableOrIdentical`.
    pub(super) fn enumerable_or_identical(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        name: &str,
    ) -> Result<bool, RootedError> {
        let key = c.string_rooted(name);
        if has_enumerable(c, right, key)? {
            return Ok(true);
        }
        let right_value = c.get_property_rooted(right, key)?;
        if self.mode == Mode::Partial {
            let empty_message = name == "message"
                && c.string_code_units(right_value)?
                    .is_some_and(|units| units.is_empty());
            if is_undefined(c, right_value) || empty_message {
                return Ok(true);
            }
        }
        let left_value = c.get_property_rooted(left, key)?;
        self.equal(c, left_value, right_value)
    }

    /// `getOwnNonIndexProperties(val2, filter)` and its count check against `left`.
    pub(super) fn non_index_keys(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<Option<Vec<RootId>>, RootedError> {
        let keys =
            |c: &mut Context<'_>, value: RootId, mode: Mode| -> Result<Vec<RootId>, RootedError> {
                let mut keys = c.own_non_index_keys_rooted(value, true)?;
                if mode == Mode::Loose {
                    let mut strings = Vec::with_capacity(keys.len());
                    for key in keys {
                        if !c.is_symbol_rooted(key)? {
                            strings.push(key);
                        }
                    }
                    keys = strings;
                }
                Ok(keys)
            };
        let right_keys = keys(c, right, self.mode)?;
        if self.mode != Mode::Partial && right_keys.len() != keys(c, left, self.mode)?.len() {
            return Ok(None);
        }
        Ok(Some(right_keys))
    }

    /// `keyCheck`: the same enumerable own keys and symbols, then `objEquiv`.
    pub(super) fn key_check(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        iteration: Iteration,
        keys: Option<Vec<RootId>>,
    ) -> Result<bool, RootedError> {
        let array_like = keys.is_some();
        let mut keys = match keys {
            Some(keys) => keys,
            None => object_keys(c, right)?,
        };
        if !array_like && !self.own_keys_match(c, left, right, &mut keys)? {
            return Ok(false);
        }
        if keys.is_empty() && holds_nothing(c, right, iteration)? {
            return Ok(true);
        }
        self.compare_members(c, left, right, &keys, iteration)
    }

    /// The members of a pair that is not already being compared: a cycle compares equal.
    fn compare_members(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        keys: &[RootId],
        iteration: Iteration,
    ) -> Result<bool, RootedError> {
        if self.in_progress_cycle(c, left, right)? {
            return Ok(true);
        }
        self.in_progress.extend([left, right]);
        let equal = self.object_equivalent(c, left, right, keys, iteration);
        self.in_progress.truncate(self.in_progress.len() - SIDES);
        equal
    }

    /// Whether both `left` and `right` are already being compared further up.
    fn in_progress_cycle(
        &self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
    ) -> Result<bool, RootedError> {
        let mut seen = [false; SIDES];
        for &value in &self.in_progress {
            seen[0] |= c.strict_equal_rooted(value, left)?;
            seen[1] |= c.strict_equal_rooted(value, right)?;
        }
        Ok(seen == [true; SIDES])
    }

    /// The key count and symbol checks of the mode; partial mode adds `right`'s symbols to
    /// `keys` instead.
    fn own_keys_match(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        keys: &mut Vec<RootId>,
    ) -> Result<bool, RootedError> {
        if self.mode == Mode::Partial {
            return partial_symbols_extend(c, left, right, keys);
        }
        if keys.len() != object_keys(c, left)?.len() {
            return Ok(false);
        }
        Ok(self.mode != Mode::Strict || self.symbols_match(c, left, right, keys)?)
    }

    /// Strict mode's enumerable own symbols: the same on both sides, appended to `keys`.
    fn symbols_match(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        keys: &mut Vec<RootId>,
    ) -> Result<bool, RootedError> {
        let mut count = 0;
        for key in own_symbols(c, left)? {
            if has_enumerable(c, left, key)? {
                if !has_enumerable(c, right, key)? {
                    return Ok(false);
                }
                keys.push(key);
                count += 1;
            } else if has_enumerable(c, right, key)? {
                return Ok(false);
            }
        }
        let mut right_count = 0;
        for key in own_symbols(c, right)? {
            if has_enumerable(c, right, key)? {
                right_count += 1;
            }
        }
        Ok(right_count == count)
    }

    /// `objEquiv`: the keys' values, then the container's members.
    fn object_equivalent(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        keys: &[RootId],
        iteration: Iteration,
    ) -> Result<bool, RootedError> {
        if !self.own_keys_equal(c, left, right, keys)? {
            return Ok(false);
        }
        self.members_equal(c, left, right, iteration)
    }

    /// Each of `keys` is an enumerable own property of both, with equal values.
    fn own_keys_equal(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        keys: &[RootId],
    ) -> Result<bool, RootedError> {
        for &key in keys {
            if !self.own_key_equal(c, left, right, key)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn own_key_equal(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        key: RootId,
    ) -> Result<bool, RootedError> {
        let Some(fields) = c.own_property_fields_rooted(left, key)? else {
            return Ok(false);
        };
        if fields.enumerable != Some(true) {
            return Ok(false);
        }
        let left_value = match fields.value {
            Some(value) if !is_undefined(c, value) => value,
            _ => c.get_property_rooted(left, key)?,
        };
        let right_value = c.get_property_rooted(right, key)?;
        self.equal(c, left_value, right_value)
    }

    /// The container members that `iteration` walks.
    fn members_equal(
        &mut self,
        c: &mut Context<'_>,
        left: RootId,
        right: RootId,
        iteration: Iteration,
    ) -> Result<bool, RootedError> {
        match iteration {
            Iteration::Array if self.mode == Mode::Partial => {
                self.partial_array_equivalent(c, left, right)
            }
            Iteration::Array => self.array_equivalent(c, left, right),
            Iteration::Set => self.set_equivalent(c, left, right),
            Iteration::Map => self.map_equivalent(c, left, right),
            Iteration::None => Ok(true),
        }
    }
}
