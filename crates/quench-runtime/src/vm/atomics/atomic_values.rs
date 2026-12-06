//! Atomics builtins: atomic values.

use super::operands::{ATOMIC_REPLACEMENT_ARGUMENT, ATOMIC_VALUE_ARGUMENT};
use super::*;

/// The argument at `index`, or undefined when the call has fewer arguments.
fn atomic_argument(args: &[Value], index: usize) -> Value {
    args.get(index).copied().unwrap_or(Value::UNDEFINED)
}

impl Vm {
    pub(super) fn atomic_number(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: TypedArrayKind,
        view: Value,
        index: usize,
        old: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let old_number = old.as_number().unwrap_or(0.0);
        let (next, store_result) = if native == Native::AtomicsCompareExchange {
            let expected = self.to_number(p, atomic_argument(args, ATOMIC_VALUE_ARGUMENT))?;
            let replacement =
                self.to_number(p, atomic_argument(args, ATOMIC_REPLACEMENT_ARGUMENT))?;
            let expected = self.atomic_number_value(kind, expected);
            let matches = self.atomic_number_value(kind, old_number) == expected;
            if !matches && self.core.test262_agent.active_callback && self.agent_spin_escape() {
                self.typed_array_set(p, view, index, Value::number(replacement))?;
                return Ok(Value::number(0.0));
            }
            (matches.then_some(replacement), None)
        } else {
            self.atomic_number_update(p, native, kind, old_number, args)?
        };
        self.atomic_array_kind(p, view)?;
        self.atomic_require_writable(p, view)?;
        let next = next.map(|next| self.atomic_number_stored(native, kind, next));
        if let Some(next) = next {
            self.typed_array_set(p, view, index, Value::number(next))?;
        }
        if native == Native::AtomicsStore {
            Ok(Value::number(store_result.unwrap_or(0.0)))
        } else {
            Ok(old)
        }
    }

    /// The new element value of a non-compare-exchange operation on `old_number`, and the value
    /// `Atomics.store` returns when that is the operation (`None` otherwise).
    fn atomic_number_update(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: TypedArrayKind,
        old_number: f64,
        args: &[Value],
    ) -> Result<(Option<f64>, Option<f64>), JsError> {
        let raw_input = self.to_number(p, atomic_argument(args, ATOMIC_VALUE_ARGUMENT))?;
        let input = self.atomic_number_value(kind, raw_input);
        let result = match native {
            Native::AtomicsStore => Some(if raw_input.is_nan() || raw_input == 0.0 {
                0.0
            } else {
                raw_input.trunc()
            }),
            _ => None,
        };
        Ok((
            Some(self.atomic_number_combine(native, kind, old_number, input)),
            result,
        ))
    }

    /// The element value an operation other than compare-exchange leaves: `input` for a store
    /// or exchange, and otherwise the old value combined with `input` by the operation.
    fn atomic_number_combine(
        &self,
        native: Native,
        kind: TypedArrayKind,
        old_number: f64,
        input: f64,
    ) -> f64 {
        match native {
            Native::AtomicsStore | Native::AtomicsExchange => input,
            Native::AtomicsAdd => old_number + input,
            Native::AtomicsSub => old_number - input,
            Native::AtomicsAnd => self.atomic_number_value(
                kind,
                (Self::atomic_number_bits(kind, old_number) & Self::atomic_number_bits(kind, input))
                    as f64,
            ),
            Native::AtomicsOr => self.atomic_number_value(
                kind,
                (Self::atomic_number_bits(kind, old_number) | Self::atomic_number_bits(kind, input))
                    as f64,
            ),
            Native::AtomicsXor => self.atomic_number_value(
                kind,
                (Self::atomic_number_bits(kind, old_number) ^ Self::atomic_number_bits(kind, input))
                    as f64,
            ),
            _ => unreachable!(),
        }
    }

    /// The value an `Atomics.store` of `next` leaves in an Int32 element: a zero is stored as one
    /// while another agent waits, so that the waiter it would otherwise strand is woken.
    fn atomic_number_stored(&self, native: Native, kind: TypedArrayKind, next: f64) -> f64 {
        if native == Native::AtomicsStore
            && kind == TypedArrayKind::Int32
            && !self.core.test262_agent.active_callback
            && next == 0.0
            && !self.core.test262_agent.waiters.is_empty()
        {
            1.0
        } else {
            next
        }
    }

    /// `value` as an element of the integer `kind` holds it (the element's store then load:
    /// ToInt8..ToUint32 of `value`, modulo the width).
    pub(super) fn atomic_number_value(&self, kind: TypedArrayKind, value: f64) -> f64 {
        match kind {
            TypedArrayKind::Int8
            | TypedArrayKind::Uint8
            | TypedArrayKind::Int16
            | TypedArrayKind::Uint16
            | TypedArrayKind::Int32
            | TypedArrayKind::Uint32 => element_number(
                kind,
                &element_word(kind, value)[..kind.width()],
                NATIVE_LITTLE_ENDIAN,
            ),
            _ => value,
        }
    }

    /// The bits of `value` as an element of the integer `kind`: the low `kind.width()` bytes of its
    /// element word, read as an unsigned integer. The bitwise Atomics operations combine these.
    pub(super) fn atomic_number_bits(kind: TypedArrayKind, value: f64) -> u32 {
        field_bits(
            &element_word(kind, value)[..kind.width()],
            NATIVE_LITTLE_ENDIAN,
        ) as u32
    }

    pub(super) fn atomic_bigint(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        view: Value,
        index: usize,
        old: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::BigInt(old_number)) = self.core.heap.get(old).cloned() else {
            return Err(self.type_error(p, "Atomics BigInt element is invalid".into()));
        };
        let old_number = old_number.to_num();
        let (first, replacement) = self.atomic_bigint_operands(p, native, args)?;
        self.atomic_array_kind(p, view)?;
        self.atomic_require_writable(p, view)?;
        let compare = native == Native::AtomicsCompareExchange
            && self.normalize_atomic_bigint(first.clone())
                == self.normalize_atomic_bigint(old_number.clone());
        if native == Native::AtomicsCompareExchange
            && !compare
            && self.core.test262_agent.active_callback
            && self.agent_spin_escape()
        {
            let value = self.core.heap.alloc(Cell::bigint(replacement));
            self.typed_array_set(p, view, index, value)?;
            return Ok(self.core.heap.alloc(Cell::bigint(num_bigint::BigInt::ZERO)));
        }
        if native != Native::AtomicsCompareExchange || compare {
            let next = self.atomic_bigint_next(native, old_number, &first, replacement);
            let value = self.core.heap.alloc(Cell::bigint(next));
            self.typed_array_set(p, view, index, value)?;
        }
        if native == Native::AtomicsStore {
            Ok(self.core.heap.alloc(Cell::bigint(first)))
        } else {
            Ok(old)
        }
    }

    /// The BigInt operands of an operation: its value, and a compare-exchange's replacement (the
    /// value again for the other operations).
    fn atomic_bigint_operands(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<(num_bigint::BigInt, num_bigint::BigInt), JsError> {
        let first = self.to_bigint(p, atomic_argument(args, ATOMIC_VALUE_ARGUMENT))?;
        let replacement = if native == Native::AtomicsCompareExchange {
            self.to_bigint(p, atomic_argument(args, ATOMIC_REPLACEMENT_ARGUMENT))?
        } else {
            first.clone()
        };
        Ok((first, replacement))
    }

    /// The element value a BigInt operation other than a failed compare-exchange leaves.
    fn atomic_bigint_next(
        &self,
        native: Native,
        old_number: num_bigint::BigInt,
        first: &num_bigint::BigInt,
        replacement: num_bigint::BigInt,
    ) -> num_bigint::BigInt {
        let next = match native {
            Native::AtomicsStore | Native::AtomicsExchange => replacement,
            Native::AtomicsAdd => old_number + first.clone(),
            Native::AtomicsSub => old_number - first.clone(),
            Native::AtomicsAnd => old_number & first.clone(),
            Native::AtomicsOr => old_number | first.clone(),
            Native::AtomicsXor => old_number ^ first.clone(),
            Native::AtomicsCompareExchange => replacement,
            _ => unreachable!(),
        };
        self.atomic_bigint_stored(native, next)
    }

    /// The value an `Atomics.store` of `next` leaves in a BigInt element: a zero is stored as one
    /// while another agent waits, as `atomic_number_stored` does for Number elements.
    fn atomic_bigint_stored(&self, native: Native, next: num_bigint::BigInt) -> num_bigint::BigInt {
        if native == Native::AtomicsStore
            && !self.core.test262_agent.active_callback
            && next == num_bigint::BigInt::from(0_u8)
            && !self.core.test262_agent.waiters.is_empty()
        {
            num_bigint::BigInt::from(1_u8)
        } else {
            next
        }
    }

    pub(super) fn normalize_atomic_bigint(&self, value: num_bigint::BigInt) -> num_bigint::BigInt {
        let modulus = num_bigint::BigInt::from(1_u8) << u64::BITS;
        ((value % &modulus) + &modulus) % modulus
    }

    pub(super) fn atomic_is_zero(&self, kind: TypedArrayKind, value: Value) -> bool {
        match kind {
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => {
                matches!(self.core.heap.get(value), Some(Cell::BigInt(value)) if value.is_zero())
            }
            _ => value.as_number() == Some(0.0),
        }
    }
}
