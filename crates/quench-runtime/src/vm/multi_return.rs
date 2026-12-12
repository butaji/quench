//! Multi-return value channel on the VM (`CallState::extra_returns`, `last_return_count`).

use super::*;

const SINGLE_RETURN_COUNT: u32 = 1;

impl Vm {
    /// Stores a slice of return values on `CallState` without allocating when `values.len() <= 1`,
    /// returning the primary value (`values[0]` or `Value::UNDEFINED` when empty).
    #[inline]
    pub fn set_return_values(&mut self, values: &[Value]) -> Value {
        self.call.extra_returns.clear();
        self.call.last_return_count = u32::try_from(values.len()).unwrap_or(u32::MAX);
        self.call.return_gen = self.call.return_gen.wrapping_add(1);
        if values.len() > 1 {
            self.call.extra_returns.extend_from_slice(&values[1..]);
        }
        values.first().copied().unwrap_or(Value::UNDEFINED)
    }

    /// Takes any trailing return values past the primary return value and resets the count to `1`.
    #[inline]
    pub fn take_extra_returns(&mut self) -> Vec<Value> {
        self.call.last_return_count = SINGLE_RETURN_COUNT;
        self.call.return_gen = self.call.return_gen.wrapping_add(1);
        std::mem::take(&mut self.call.extra_returns)
    }

    /// Returns the first trailing return value past the primary value (`Value::UNDEFINED` if none)
    /// and resets multi-return state without reallocating `extra_returns`.
    #[inline]
    pub fn take_first_extra_return(&mut self) -> Value {
        let first = self
            .call
            .extra_returns
            .first()
            .copied()
            .unwrap_or(Value::UNDEFINED);
        self.reset_extra_returns_if_set();
        first
    }

    /// Number of values produced by the most recent multi-return call or resumption (`1` by default).
    #[inline]
    pub fn last_return_count(&self) -> u32 {
        self.call.last_return_count
    }

    /// The value count a `Return` leaves its caller: zero for a `Return` of no values
    /// (`WideInstruction::returns_no_values`), else one, clearing any stale trailing values.
    #[inline]
    pub fn settle_return_count(&mut self, no_values: bool) {
        if no_values {
            if self.call.last_return_count > SINGLE_RETURN_COUNT {
                self.set_empty_return_cold();
            } else {
                self.call.last_return_count = 0;
                self.call.return_gen = self.call.return_gen.wrapping_add(1);
            }
        } else {
            self.reset_extra_returns_if_set();
        }
    }

    /// Fast inline guard run before non-tail returns to avoid stale trailing return state.
    #[inline]
    pub fn reset_extra_returns_if_set(&mut self) {
        if self.call.last_return_count != SINGLE_RETURN_COUNT {
            self.clear_extra_returns_cold();
        }
    }

    /// Sets return count to zero when `last_return_count <= 1` (checked by caller).
    #[inline]
    pub fn set_zero_return_count_inline(&mut self) {
        debug_assert!(self.call.last_return_count <= SINGLE_RETURN_COUNT);
        self.call.last_return_count = 0;
        self.call.return_gen = self.call.return_gen.wrapping_add(1);
    }

    #[cold]
    #[inline(never)]
    fn set_empty_return_cold(&mut self) {
        self.call.extra_returns.clear();
        self.call.last_return_count = 0;
        self.call.return_gen = self.call.return_gen.wrapping_add(1);
    }

    /// Cold path clearing stale multi-return state and advancing `return_gen`.
    #[cold]
    #[inline(never)]
    pub fn clear_extra_returns_cold(&mut self) {
        self.call.extra_returns.clear();
        self.call.last_return_count = SINGLE_RETURN_COUNT;
        self.call.return_gen = self.call.return_gen.wrapping_add(1);
    }

    /// Collects the primary return value and any trailing multi-return values into a `Vec<Value>`,
    /// resetting `CallState` back to single-return mode.
    #[inline]
    pub(in crate::vm) fn collect_all_returns(&mut self, first: Value) -> Vec<Value> {
        let count = self.call.last_return_count;
        if count == 0 {
            self.clear_extra_returns_cold();
            return Vec::new();
        }
        if count == SINGLE_RETURN_COUNT && self.call.extra_returns.is_empty() {
            return vec![first];
        }
        let extra = self.take_extra_returns();
        let mut all = Vec::with_capacity(1 + extra.len());
        all.push(first);
        all.extend(extra);
        all
    }
}
