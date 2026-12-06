//! Atomics builtins: wait notify.

use super::operands::{
    ATOMIC_NOTIFY_COUNT_ARGUMENT, ATOMIC_TIMEOUT_ARGUMENT, ATOMIC_VALUE_ARGUMENT,
};
use super::*;

impl Vm {
    /// The timeout argument of `Atomics.wait` or `Atomics.waitAsync`, or `None` when it is absent.
    fn atomic_wait_timeout_argument(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Option<f64>, JsError> {
        let timeout = self.to_number(
            p,
            args.get(ATOMIC_TIMEOUT_ARGUMENT)
                .copied()
                .unwrap_or(Value::UNDEFINED),
        )?;
        Ok(if args.len() > ATOMIC_TIMEOUT_ARGUMENT {
            Some(timeout)
        } else {
            None
        })
    }

    pub(super) fn atomic_wait(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (kind, index) = self.atomic_wait_target(p, view, args)?;
        let expected = self.atomic_wait_expected(p, kind, args)?;
        let equal = self.atomic_wait_equal(p, kind, view, index, expected)?;
        let timeout = self.atomic_wait_timeout_argument(p, args)?;
        let state = if equal { "timed-out" } else { "not-equal" };
        if native == Native::AtomicsWait {
            return self.atomic_wait_sync(p, view, index, equal, timeout, state);
        }
        let is_async = equal && timeout.is_none_or(|value| value.is_nan() || value > 0.0);
        let value = if is_async {
            self.atomic_wait_async_promise(p, view, index, timeout)?
        } else {
            self.core.heap.alloc_string(state.into())
        };
        let result = self.object();
        self.set_named(
            p,
            result,
            "async",
            if is_async { Value::TRUE } else { Value::FALSE },
        )?;
        self.set_named(p, result, "value", value)?;
        Ok(result)
    }

    /// The element kind and index `Atomics.wait` reads, after the checks it makes on them: the
    /// array must be a shared waitable array.
    fn atomic_wait_target(
        &mut self,
        p: &ResidualProgram,
        view: Value,
        args: &[Value],
    ) -> Result<(TypedArrayKind, usize), JsError> {
        let kind = self.atomic_array_kind(p, view)?;
        if !kind.is_waitable() || self.typed_array_shared(view) != Some(true) {
            return Err(self.type_error(
                p,
                "Atomics wait requires shared Int32Array or BigInt64Array".into(),
            ));
        }
        let length = self.typed_array_length(view).unwrap_or(0);
        let index = self.atomic_index(p, args.get(1).copied())?;
        self.atomic_validate_index(p, length, index)?;
        Ok((kind, index))
    }

    /// The expected value `Atomics.wait` compares the element with, as the element's type holds it.
    fn atomic_wait_expected(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let argument = args
            .get(ATOMIC_VALUE_ARGUMENT)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        if kind == TypedArrayKind::Int32 {
            let number = self.to_number(p, argument)?;
            Ok(Value::number(self.atomic_number_value(kind, number)))
        } else {
            let value = self.to_bigint(p, argument)?;
            let normalized = self.normalize_atomic_bigint(value);
            Ok(self.core.heap.alloc(Cell::bigint(normalized)))
        }
    }

    /// Whether the element at `index` holds `expected`.
    fn atomic_wait_equal(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        view: Value,
        index: usize,
        expected: Value,
    ) -> Result<bool, JsError> {
        let current = self
            .typed_array_get(view, index)
            .unwrap_or(Value::UNDEFINED);
        Ok(if kind == TypedArrayKind::Int32 {
            current.as_number() == expected.as_number()
        } else {
            let current = self.to_bigint(p, current)?;
            let expected = self.to_bigint(p, expected)?;
            self.normalize_atomic_bigint(current) == self.normalize_atomic_bigint(expected)
        })
    }

    /// The deadline of a wait with a finite positive `timeout` in milliseconds, from now.
    fn atomic_wait_deadline(timeout: Option<f64>) -> Option<Instant> {
        timeout
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(|value| {
                Instant::now() + std::time::Duration::from_secs_f64(value / AGENT_SLEEP_UNIT_MS)
            })
    }

    /// The errors `Atomics.wait` raises in the main agent: it cannot block here when blocking is
    /// not allowed, and it cannot wait indefinitely when the value is equal.
    fn atomic_wait_main_agent_checks(
        &mut self,
        p: &ResidualProgram,
        equal: bool,
        timeout: Option<f64>,
    ) -> Result<(), JsError> {
        if equal && !self.core.host.can_block() {
            return Err(self.type_error(p, "Atomics.wait cannot block in this agent".into()));
        }
        if equal && timeout.is_none_or(|value| !value.is_finite()) {
            return Err(self.type_error(p, "Atomics.wait cannot block indefinitely".into()));
        }
        Ok(())
    }

    /// `Atomics.wait`, which returns at once in the main agent and, inside an agent's callback,
    /// queues the wait for the agent scheduler and returns "ok".
    fn atomic_wait_sync(
        &mut self,
        p: &ResidualProgram,
        view: Value,
        index: usize,
        equal: bool,
        timeout: Option<f64>,
        state: &str,
    ) -> Result<Value, JsError> {
        if !self.core.test262_agent.active_callback {
            self.atomic_wait_main_agent_checks(p, equal, timeout)?;
            return Ok(self.core.heap.alloc_string(state.into()));
        }
        if !equal
            || timeout.is_some_and(|value| value.is_finite() && value <= AGENT_YIELD_TIMEOUT_MS)
        {
            return Ok(self.core.heap.alloc_string(state.into()));
        }
        let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
        let id = self.core.test262_agent.next_waiter;
        self.core.test262_agent.next_waiter += 1;
        let deadline = Self::atomic_wait_deadline(timeout);
        self.core.test262_agent.waiters.push(AgentWaiter {
            id,
            buffer,
            index,
            report: None,
            followups: Vec::new(),
            deadline,
            timeout_ms: timeout.filter(|value| value.is_finite()),
            woken: false,
            async_promise: None,
        });
        self.core.test262_agent.current_waiter = Some(id);
        Ok(self.core.heap.alloc_string("ok".into()))
    }

    /// The promise of an `Atomics.waitAsync` that waits: already settled as "timed-out" for a
    /// short timeout, and otherwise registered as an agent waiter that settles when woken.
    fn atomic_wait_async_promise(
        &mut self,
        p: &ResidualProgram,
        view: Value,
        index: usize,
        timeout: Option<f64>,
    ) -> Result<Value, JsError> {
        let promise = self.promise_object()?;
        if timeout.is_some_and(|value| value.is_finite() && value <= AGENT_YIELD_TIMEOUT_MS) {
            let timeout_result = self.core.heap.alloc_string("timed-out".into());
            self.promise_settle(p, promise, PromiseState::Fulfilled, timeout_result)?;
        } else {
            let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
            let deadline = Self::atomic_wait_deadline(timeout);
            self.core.test262_agent.waiters.push(AgentWaiter {
                id: self.core.test262_agent.next_waiter,
                buffer,
                index,
                report: None,
                followups: Vec::new(),
                deadline,
                timeout_ms: None,
                woken: false,
                async_promise: Some(promise),
            });
            self.core.test262_agent.next_waiter += 1;
        }
        Ok(promise)
    }

    pub(super) fn atomics_notify(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.atomic_array_kind(p, view)?;
        if !kind.is_waitable() {
            return Err(self.type_error(
                p,
                "Atomics.notify requires Int32Array or BigInt64Array".into(),
            ));
        }
        let length = self.typed_array_length(view).unwrap_or(0);
        let index = self.atomic_index(p, args.get(1).copied())?;
        self.atomic_validate_index(p, length, index)?;
        let limit = self.atomic_notify_limit(p, args.get(ATOMIC_NOTIFY_COUNT_ARGUMENT).copied())?;
        if self.typed_array_shared(view) != Some(true) {
            return Ok(Value::number(0.0));
        }
        let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
        let woken = self.wake_waiters(p, buffer, index, limit)?;
        Ok(Value::number(woken as f64))
    }

    /// The most waiters `Atomics.notify` wakes for its count argument (`None` when absent).
    fn atomic_notify_limit(
        &mut self,
        p: &ResidualProgram,
        count_arg: Option<Value>,
    ) -> Result<usize, JsError> {
        Ok(match count_arg {
            None | Some(Value::UNDEFINED) => usize::MAX,
            Some(value) => {
                let count = self.to_number(p, value)?;
                if count.is_nan() || count <= 0.0 {
                    0
                } else if count.is_infinite() {
                    usize::MAX
                } else {
                    count.ceil() as usize
                }
            }
        })
    }

    /// Wakes up to `limit` unwoken waiters on the element at `index` of `buffer`, settling the
    /// promises of the async ones as "ok", and returns how many it woke.
    fn wake_waiters(
        &mut self,
        p: &ResidualProgram,
        buffer: Value,
        index: usize,
        limit: usize,
    ) -> Result<usize, JsError> {
        let mut woken = 0;
        let mut promises = Vec::new();
        for waiter in &mut self.core.test262_agent.waiters {
            if woken < limit && waiter.index == index && waiter.buffer == buffer && !waiter.woken {
                woken += 1;
                waiter.woken = true;
                if let Some(promise) = waiter.async_promise.take() {
                    waiter.deadline = Some(Instant::now());
                    promises.push(promise);
                }
            }
        }
        let ok = self.core.heap.alloc_string("ok".into());
        for promise in promises {
            self.promise_settle(p, promise, PromiseState::Fulfilled, ok)?;
        }
        Ok(woken)
    }

    pub(super) fn agent_spin_escape(&mut self) -> bool {
        self.core.test262_agent.spin_count = self.core.test262_agent.spin_count.saturating_add(1);
        self.core.test262_agent.spin_count > AGENT_SPIN_LIMIT
    }
}
