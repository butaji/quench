//! Atomics builtins: wait notify.

use super::*;

impl Vm {
    pub(super) fn atomic_wait(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.atomic_array_kind(p, view)?;
        if !kind.is_waitable()
            || self.typed_array_shared(view) != Some(true)
        {
            return Err(self.type_error(
                p,
                "Atomics wait requires shared Int32Array or BigInt64Array".into(),
            ));
        }
        let length = self.typed_array_length(view).unwrap_or(0);
        let index = self.atomic_index(p, args.get(1).copied())?;
        self.atomic_validate_index(p, length, index)?;
        let expected = if kind == TypedArrayKind::Int32 {
            let number = self.to_number(p, args.get(2).copied().unwrap_or(Value::UNDEFINED))?;
            Value::number(self.atomic_number_value(kind, number))
        } else {
            let value = self.to_bigint(p, args.get(2).copied().unwrap_or(Value::UNDEFINED))?;
            let normalized = self.normalize_atomic_bigint(value);
            self.heap.alloc(Cell::bigint(normalized))
        };
        let current = self
            .typed_array_get(view, index)
            .unwrap_or(Value::UNDEFINED);
        let equal = if kind == TypedArrayKind::Int32 {
            current.as_number() == expected.as_number()
        } else {
            let current = self.to_bigint(p, current)?;
            let expected = self.to_bigint(p, expected)?;
            self.normalize_atomic_bigint(current) == self.normalize_atomic_bigint(expected)
        };
        let timeout = self.to_number(p, args.get(3).copied().unwrap_or(Value::UNDEFINED))?;
        let timeout = if args.len() > 3 { Some(timeout) } else { None };
        let state = if equal { "timed-out" } else { "not-equal" };
        if native == Native::AtomicsWait {
            if !self.test262_agent.active_callback {
                if equal && !self.host.can_block() {
                    return Err(
                        self.type_error(p, "Atomics.wait cannot block in this agent".into())
                    );
                }
                if equal && timeout.is_none_or(|value| !value.is_finite()) {
                    return Err(self.type_error(p, "Atomics.wait cannot block indefinitely".into()));
                }
                return Ok(self.heap.alloc_string(state.into()));
            }
            if !equal
                || timeout.is_some_and(|value| value.is_finite() && value <= AGENT_YIELD_TIMEOUT_MS)
            {
                return Ok(self.heap.alloc_string(state.into()));
            }
            let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
            let id = self.test262_agent.next_waiter;
            self.test262_agent.next_waiter += 1;
            let deadline = timeout
                .filter(|value| value.is_finite() && *value > 0.0)
                .map(|value| {
                    Instant::now() + std::time::Duration::from_secs_f64(value / AGENT_SLEEP_UNIT_MS)
                });
            self.test262_agent.waiters.push(AgentWaiter {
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
            self.test262_agent.current_waiter = Some(id);
            return Ok(self.heap.alloc_string("ok".into()));
        }
        let is_async = equal && timeout.is_none_or(|value| value.is_nan() || value > 0.0);
        let value = if is_async {
            let promise = self.promise_object()?;
            if timeout.is_some_and(|value| value.is_finite() && value <= AGENT_YIELD_TIMEOUT_MS) {
                let timeout_result = self.heap.alloc_string("timed-out".into());
                self.promise_settle(p, promise, PromiseState::Fulfilled, timeout_result)?;
            } else {
                let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
                let deadline = timeout
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .map(|value| {
                        Instant::now()
                            + std::time::Duration::from_secs_f64(value / AGENT_SLEEP_UNIT_MS)
                    });
                self.test262_agent.waiters.push(AgentWaiter {
                    id: self.test262_agent.next_waiter,
                    buffer,
                    index,
                    report: None,
                    followups: Vec::new(),
                    deadline,
                    timeout_ms: None,
                    woken: false,
                    async_promise: Some(promise),
                });
                self.test262_agent.next_waiter += 1;
            }
            promise
        } else {
            self.heap.alloc_string(state.into())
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

    pub(super) fn atomics_notify(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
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
        let limit = match args.get(2).copied() {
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
        };
        if self.typed_array_shared(view) != Some(true) {
            return Ok(Value::number(0.0));
        }
        let buffer = self.typed_array_buffer(view).unwrap_or(Value::UNDEFINED);
        let mut woken = 0;
        let mut promises = Vec::new();
        for waiter in &mut self.test262_agent.waiters {
            if woken < limit && waiter.index == index && waiter.buffer == buffer && !waiter.woken {
                woken += 1;
                waiter.woken = true;
                if let Some(promise) = waiter.async_promise.take() {
                    waiter.deadline = Some(Instant::now());
                    promises.push(promise);
                }
            }
        }
        let ok = self.heap.alloc_string("ok".into());
        for promise in promises {
            self.promise_settle(p, promise, PromiseState::Fulfilled, ok)?;
        }
        Ok(Value::number(woken as f64))
    }

    pub(super) fn agent_spin_escape(&mut self) -> bool {
        self.test262_agent.spin_count = self.test262_agent.spin_count.saturating_add(1);
        self.test262_agent.spin_count > AGENT_SPIN_LIMIT
    }
}
