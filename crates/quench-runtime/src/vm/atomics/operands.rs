//! The operands of an `Atomics` access: the arguments it converts before the access.

use super::*;

/// The argument of `Atomics` that holds an operation's value (the expected value of a
/// compare-exchange), and the one that holds its replacement.
pub(super) const ATOMIC_VALUE_ARGUMENT: usize = 2;
pub(super) const ATOMIC_REPLACEMENT_ARGUMENT: usize = 3;
/// The argument of `Atomics.notify` that holds its waiter count.
pub(super) const ATOMIC_NOTIFY_COUNT_ARGUMENT: usize = 2;
/// The argument of `Atomics.wait` and `Atomics.waitAsync` that holds the timeout.
pub(super) const ATOMIC_TIMEOUT_ARGUMENT: usize = 3;
/// The seconds of a wait timeout are capped at half of `u64::MAX`, so that the duration they
/// make cannot overflow.
const WAIT_TIMEOUT_CAP_DIVISOR: f64 = 2.0;

/// The operands an `Atomics` access reads from its arguments, converted by `atomic_operands`.
pub(super) struct AtomicOperands {
    /// The converted value, or the expected value of a compare-exchange.
    pub(super) first: u64,
    /// The converted replacement of a compare-exchange.
    pub(super) replacement: u64,
    /// The value `Atomics.store` returns: the converted value as a Number or BigInt.
    pub(super) stored: Option<Value>,
    /// How many waiters `Atomics.notify` wakes.
    pub(super) count: usize,
    /// The wait timeout, `None` when the wait has none.
    pub(super) timeout: Option<std::time::Duration>,
}

/// The number of waiters `Atomics.notify` wakes for a count argument `n`: none for NaN or a
/// count that is not positive, every waiter for an infinite count, and otherwise `n` truncated.
pub(super) fn notify_count(n: f64) -> usize {
    if n.is_nan() || n <= 0.0 {
        0
    } else if n.is_infinite() {
        usize::MAX
    } else {
        n.trunc() as usize
    }
}

impl Vm {
    /// Converts the operands `native` reads from `args`, in the order the spec reads them: a
    /// `notify` count, a write's value and replacement, and a wait's timeout.
    pub(super) fn atomic_operands(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: TypedArrayKind,
        args: &[Value],
    ) -> Result<AtomicOperands, JsError> {
        let mut operands = AtomicOperands {
            first: 0,
            replacement: 0,
            stored: None,
            count: usize::MAX,
            timeout: None,
        };
        if native == Native::AtomicsNotify {
            operands.count = self.atomic_notify_count_arg(p, args)?;
        } else if native != Native::AtomicsLoad {
            self.atomic_write_operands(p, native, kind, args, &mut operands)?;
        }
        if waits(native) {
            operands.timeout = self.atomic_wait_timeout(p, args)?;
        }
        Ok(operands)
    }

    /// The converted value a write-like access stores (`first` and `stored`), and for a
    /// compare-exchange the converted replacement.
    fn atomic_write_operands(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: TypedArrayKind,
        args: &[Value],
        operands: &mut AtomicOperands,
    ) -> Result<(), JsError> {
        let (first, stored) = self.atomic_operand(
            p,
            kind,
            args.get(ATOMIC_VALUE_ARGUMENT)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        operands.first = first;
        operands.stored = Some(stored);
        if native == Native::AtomicsCompareExchange {
            let (replacement, _) = self.atomic_operand(
                p,
                kind,
                args.get(ATOMIC_REPLACEMENT_ARGUMENT)
                    .copied()
                    .unwrap_or(Value::UNDEFINED),
            )?;
            operands.replacement = replacement;
        }
        Ok(())
    }

    /// The waiter count `Atomics.notify` reads from its count argument; every waiter when the
    /// argument is absent or undefined.
    pub(super) fn atomic_notify_count_arg(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<usize, JsError> {
        match args.get(ATOMIC_NOTIFY_COUNT_ARGUMENT).copied() {
            Some(v) if !v.is_undefined() => Ok(notify_count(self.to_number(p, v)?)),
            _ => Ok(usize::MAX),
        }
    }

    /// The bits `Atomics` stores for `value` converted to `kind`'s element type, and the value
    /// `Atomics.store` returns for it.
    pub(super) fn atomic_operand(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        value: Value,
    ) -> Result<(u64, Value), JsError> {
        if kind.is_bigint() {
            let n = self.to_bigint(p, value)?;
            let stored = self.heap.alloc(Cell::bigint(n.clone()));
            let bits = u64::try_from(self.normalize_atomic_bigint(n))
                .map_err(|_| self.expected_error(p, Expected::InvalidAtomicBigInt))?;
            Ok((bits, stored))
        } else {
            let n = self.to_number(p, value)?;
            let integer = if n.is_nan() || n == 0.0 {
                0.0
            } else {
                n.trunc()
            };
            let bits = field_bits(&element_word(kind, n)[..kind.width()], NATIVE_LITTLE_ENDIAN);
            Ok((bits, Value::number(integer)))
        }
    }

    /// The timeout `Atomics.wait` reads from its fourth argument: `None` when it is NaN or
    /// infinite, and otherwise the milliseconds as a duration that `from_secs_f64` accepts.
    pub(super) fn atomic_wait_timeout(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Option<std::time::Duration>, JsError> {
        let n = self.to_number(
            p,
            args.get(ATOMIC_TIMEOUT_ARGUMENT)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        Ok(if n.is_nan() || n == f64::INFINITY {
            None
        } else {
            Some(std::time::Duration::from_secs_f64(
                (n.max(0.0) / crate::units::MILLISECONDS_PER_SECOND)
                    .min(u64::MAX as f64 / WAIT_TIMEOUT_CAP_DIVISOR),
            ))
        })
    }
}
