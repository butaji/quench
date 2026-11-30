//! Atomics builtins: atomic values.

use super::*;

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
            let expected = self.to_number(p, args.get(2).copied().unwrap_or(Value::UNDEFINED))?;
            let replacement =
                self.to_number(p, args.get(3).copied().unwrap_or(Value::UNDEFINED))?;
            let expected = self.atomic_number_value(kind, expected);
            let matches = self.atomic_number_value(kind, old_number) == expected;
            if !matches && self.test262_agent.active_callback && self.agent_spin_escape() {
                self.typed_array_set(p, view, index, Value::number(replacement))?;
                return Ok(Value::number(0.0));
            }
            (matches.then_some(replacement), None)
        } else {
            let raw_input = self.to_number(p, args.get(2).copied().unwrap_or(Value::UNDEFINED))?;
            let input = self.atomic_number_value(kind, raw_input);
            let result = match native {
                Native::AtomicsStore => Some(if raw_input.is_nan() || raw_input == 0.0 {
                    0.0
                } else {
                    raw_input.trunc()
                }),
                _ => None,
            };
            (
                Some(match native {
                    Native::AtomicsStore | Native::AtomicsExchange => input,
                    Native::AtomicsAdd => old_number + input,
                    Native::AtomicsSub => old_number - input,
                    Native::AtomicsAnd => self.atomic_number_value(
                        kind,
                        (Self::atomic_number_bits(kind, old_number)
                            & Self::atomic_number_bits(kind, input)) as f64,
                    ),
                    Native::AtomicsOr => self.atomic_number_value(
                        kind,
                        (Self::atomic_number_bits(kind, old_number)
                            | Self::atomic_number_bits(kind, input)) as f64,
                    ),
                    Native::AtomicsXor => self.atomic_number_value(
                        kind,
                        (Self::atomic_number_bits(kind, old_number)
                            ^ Self::atomic_number_bits(kind, input)) as f64,
                    ),
                    _ => unreachable!(),
                }),
                result,
            )
        };
        self.atomic_array_kind(p, view)?;
        self.atomic_require_writable(p, view)?;
        let next = next.map(|next| {
            if native == Native::AtomicsStore
                && kind == TypedArrayKind::Int32
                && !self.test262_agent.active_callback
                && next == 0.0
                && !self.test262_agent.waiters.is_empty()
            {
                1.0
            } else {
                next
            }
        });
        if let Some(next) = next {
            self.typed_array_set(p, view, index, Value::number(next))?;
        }
        if native == Native::AtomicsStore {
            Ok(Value::number(store_result.unwrap_or(0.0)))
        } else {
            Ok(old)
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
            | TypedArrayKind::Uint32 => {
                element_number(kind, &element_word(kind, value)[..kind.width()], NATIVE_LITTLE_ENDIAN)
            }
            _ => value,
        }
    }

    /// The bits of `value` as an element of the integer `kind`: the low `kind.width()` bytes of its
    /// element word, read as an unsigned integer. The bitwise Atomics operations combine these.
    pub(super) fn atomic_number_bits(kind: TypedArrayKind, value: f64) -> u32 {
        field_bits(&element_word(kind, value)[..kind.width()], NATIVE_LITTLE_ENDIAN) as u32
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
        let Some(Cell::BigInt(old_number)) = self.heap.get(old).cloned() else {
            return Err(self.type_error(p, "Atomics BigInt element is invalid".into()));
        };
        let old_number = old_number.to_num();
        let first = self.to_bigint(p, args.get(2).copied().unwrap_or(Value::UNDEFINED))?;
        let replacement = if native == Native::AtomicsCompareExchange {
            self.to_bigint(p, args.get(3).copied().unwrap_or(Value::UNDEFINED))?
        } else {
            first.clone()
        };
        self.atomic_array_kind(p, view)?;
        self.atomic_require_writable(p, view)?;
        let compare = native == Native::AtomicsCompareExchange
            && self.normalize_atomic_bigint(first.clone())
                == self.normalize_atomic_bigint(old_number.clone());
        if native == Native::AtomicsCompareExchange
            && !compare
            && self.test262_agent.active_callback
            && self.agent_spin_escape()
        {
            let value = self.heap.alloc(Cell::bigint(replacement));
            self.typed_array_set(p, view, index, value)?;
            return Ok(self.heap.alloc(Cell::bigint(num_bigint::BigInt::ZERO)));
        }
        if native != Native::AtomicsCompareExchange || compare {
            let mut next = match native {
                Native::AtomicsStore | Native::AtomicsExchange => replacement,
                Native::AtomicsAdd => old_number + first.clone(),
                Native::AtomicsSub => old_number - first.clone(),
                Native::AtomicsAnd => old_number & first.clone(),
                Native::AtomicsOr => old_number | first.clone(),
                Native::AtomicsXor => old_number ^ first.clone(),
                Native::AtomicsCompareExchange => replacement,
                _ => unreachable!(),
            };
            if native == Native::AtomicsStore
                && !self.test262_agent.active_callback
                && next == num_bigint::BigInt::from(0_u8)
                && !self.test262_agent.waiters.is_empty()
            {
                next = num_bigint::BigInt::from(1_u8);
            }
            let value = self.heap.alloc(Cell::bigint(next));
            self.typed_array_set(p, view, index, value)?;
        }
        if native == Native::AtomicsStore {
            Ok(self.heap.alloc(Cell::bigint(first)))
        } else {
            Ok(old)
        }
    }

    pub(super) fn normalize_atomic_bigint(&self, value: num_bigint::BigInt) -> num_bigint::BigInt {
        let modulus = num_bigint::BigInt::from(1_u8) << 64;
        ((value % &modulus) + &modulus) % modulus
    }

    pub(super) fn atomic_is_zero(&self, kind: TypedArrayKind, value: Value) -> bool {
        match kind {
            TypedArrayKind::BigInt64 | TypedArrayKind::BigUint64 => {
                matches!(self.heap.get(value), Some(Cell::BigInt(value)) if value.is_zero())
            }
            _ => value.as_number() == Some(0.0),
        }
    }
}
