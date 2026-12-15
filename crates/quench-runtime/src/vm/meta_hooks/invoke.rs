//! Metadata hook invocation helpers for indexing, calls, operators, equality, and relations.

use super::super::operations::RelationalOperator;
use super::super::*;
use super::{MAX_META_CHAIN, MetaHook};

impl Vm {
    /// Reads an absent key by following `MetaHook::Index` links or calling a callable hook.
    pub(in crate::vm) fn invoke_meta_index(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        let mut current = target;
        for _ in 0..MAX_META_CHAIN {
            let Some(hook) = self.raw_meta_hook(current, MetaHook::Index) else {
                return Ok(Value::UNDEFINED);
            };
            if self.call_target(hook).is_ok() {
                return self.call_value(p, hook, Value::UNDEFINED, &[current, key]);
            }
            if self.object_data(hook).is_some() {
                let raw = self.read_own_value(p, hook, key)?;
                if !raw.is_undefined() {
                    return Ok(raw);
                }
                current = hook;
                continue;
            }
            if self.raw_meta_hook(hook, MetaHook::Call).is_some() {
                return self.call_value(p, hook, Value::UNDEFINED, &[current, key]);
            }
            return Err(self.expected_error(p, Expected::AttemptToIndexAValue));
        }
        Err(self.expected_error(p, Expected::LoopInGettable))
    }

    /// Writes an absent key via `MetaHook::NewIndex` if registered on `target`'s descriptor chain.
    pub(in crate::vm) fn invoke_meta_newindex(
        &mut self,
        p: &ResidualProgram,
        target: Value,
        key: Value,
        value: Value,
    ) -> Result<bool, JsError> {
        let mut current = target;
        for _ in 0..MAX_META_CHAIN {
            let Some(hook) = self.raw_meta_hook(current, MetaHook::NewIndex) else {
                if current == target {
                    return Ok(false);
                }
                self.raw_set_value(Some(p), current, key, value)?;
                return Ok(true);
            };
            if self.call_target(hook).is_ok() {
                self.call_value(p, hook, Value::UNDEFINED, &[current, key, value])?;
                return Ok(true);
            }
            if self.object_data(hook).is_some() {
                let raw = self.read_own_value(p, hook, key)?;
                if !raw.is_undefined() {
                    self.raw_set_value(Some(p), hook, key, value)?;
                    return Ok(true);
                }
                current = hook;
                continue;
            }
            if self.raw_meta_hook(hook, MetaHook::Call).is_some() {
                self.call_value(p, hook, Value::UNDEFINED, &[current, key, value])?;
                return Ok(true);
            }
            return Err(self.expected_error(p, Expected::AttemptToNewindexAValue));
        }
        Err(self.expected_error(p, Expected::LoopInSettable))
    }

    /// Keyed read under `KeyRule::TypedValue`: no string-to-index coercion; checks `Index` on miss.
    pub(in crate::vm) fn typed_index_read(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if self.object_data(object).is_none() {
            return self.invoke_meta_index(p, object, key);
        }
        let raw = self.read_own_value(p, object, key)?;
        if !raw.is_undefined() {
            return Ok(raw);
        }
        self.invoke_meta_index(p, object, key)
    }

    /// Keyed write under `KeyRule::TypedValue`: delegates absent keys to `NewIndex`, then writes raw.
    pub(in crate::vm) fn typed_index_write(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        if self.object_data(object).is_none() {
            if self.invoke_meta_newindex(p, object, key, value)? {
                return Ok(());
            }
            return Err(self.expected_error(p, Expected::AttemptToIndexANonTableValue));
        }
        let own_absent = self.read_own_value(p, object, key)?.is_undefined();
        if own_absent && self.invoke_meta_newindex(p, object, key, value)? {
            return Ok(());
        }
        self.raw_set_value(Some(p), object, key, value)
    }

    pub(in crate::vm) fn try_binary_meta_hook(
        &mut self,
        p: &ResidualProgram,
        hook: MetaHook,
        left: Value,
        right: Value,
    ) -> Option<Result<Value, JsError>> {
        if !self.meta_hook_reachable(hook, left) && !self.meta_hook_reachable(hook, right) {
            return None;
        }
        let method = self
            .raw_meta_hook(left, hook)
            .or_else(|| self.raw_meta_hook(right, hook))?;
        Some(self.call_value(p, method, Value::UNDEFINED, &[left, right]))
    }

    pub(in crate::vm) fn try_unary_meta_hook(
        &mut self,
        p: &ResidualProgram,
        hook: MetaHook,
        value: Value,
    ) -> Option<Result<Value, JsError>> {
        if !self.meta_hook_reachable(hook, value) {
            return None;
        }
        let method = self.raw_meta_hook(value, hook)?;
        Some(self.call_value(p, method, Value::UNDEFINED, &[value, value]))
    }

    pub(in crate::vm) fn try_eq_meta_hook(
        &mut self,
        p: &ResidualProgram,
        left: Value,
        right: Value,
    ) -> Option<Result<bool, JsError>> {
        if left == right
            || !self.meta_hook_installed(MetaHook::Eq)
            || self.object_data(left).is_none()
            || self.object_data(right).is_none()
        {
            return None;
        }
        let method = self
            .raw_meta_hook(left, MetaHook::Eq)
            .or_else(|| self.raw_meta_hook(right, MetaHook::Eq))?;
        let truth_rule = program_truth_rule(p);
        Some(
            self.call_value(p, method, Value::UNDEFINED, &[left, right])
                .map(|res| self.truthy_under(res, truth_rule)),
        )
    }

    pub(in crate::vm) fn try_relational_meta_hook(
        &mut self,
        p: &ResidualProgram,
        op: RelationalOperator,
        left: Value,
        right: Value,
    ) -> Option<Result<bool, JsError>> {
        let truth_rule = program_truth_rule(p);
        let (hook, args, negate) = match op {
            RelationalOperator::LessThan => (MetaHook::Lt, [left, right], false),
            RelationalOperator::GreaterThan => (MetaHook::Lt, [right, left], false),
            RelationalOperator::LessEqual => {
                if let Some(m) = self.meta_bin_hook(left, right, MetaHook::Le) {
                    return Some(
                        self.call_value(p, m, Value::UNDEFINED, &[left, right])
                            .map(|r| self.truthy_under(r, truth_rule)),
                    );
                }
                (MetaHook::Lt, [right, left], true)
            }
            RelationalOperator::GreaterEqual => {
                if let Some(m) = self.meta_bin_hook(right, left, MetaHook::Le) {
                    return Some(
                        self.call_value(p, m, Value::UNDEFINED, &[right, left])
                            .map(|r| self.truthy_under(r, truth_rule)),
                    );
                }
                (MetaHook::Lt, [left, right], true)
            }
        };
        let method = self.meta_bin_hook(args[0], args[1], hook)?;
        Some(
            self.call_value(p, method, Value::UNDEFINED, &args)
                .map(|res| self.truthy_under(res, truth_rule) ^ negate),
        )
    }

    fn meta_bin_hook(&self, left: Value, right: Value, hook: MetaHook) -> Option<Value> {
        if !self.meta_hook_reachable(hook, left) && !self.meta_hook_reachable(hook, right) {
            return None;
        }
        self.raw_meta_hook(left, hook)
            .or_else(|| self.raw_meta_hook(right, hook))
    }

    pub(in crate::vm) fn try_call_meta_hook(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if !self.meta_hook_reachable(MetaHook::Call, callee) {
            return None;
        }
        let hook = self.raw_meta_hook(callee, MetaHook::Call)?;
        let mut forwarded = smallvec::SmallVec::<[Value; 8]>::with_capacity(args.len() + 1);
        forwarded.push(callee);
        forwarded.extend_from_slice(args);
        Some(self.call_value(p, hook, Value::UNDEFINED, &forwarded))
    }
}

#[inline]
const fn program_truth_rule(p: &ResidualProgram) -> crate::staged::TruthRule {
    if matches!(p.key_rule, crate::bytecode::KeyRule::TypedValue) {
        crate::staged::TruthRule::NullishOrFalse
    } else {
        crate::staged::TruthRule::Coercive
    }
}
