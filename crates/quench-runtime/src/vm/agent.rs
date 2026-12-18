use super::atomics::AgentTimer;
use super::promise::PromiseState;
use super::*;
use std::time::Duration;

pub(super) const AGENT_SLEEP_UNIT_MS: f64 = 1_000.0;
pub(super) const AGENT_YIELD_TIMEOUT_MS: f64 = 1.0;
const AGENT_SMALL_TIMEOUT_MS: f64 = 100.0;
const AGENT_LONG_TIMEOUT_MS: f64 = 1_000.0;
const AGENT_HUGE_TIMEOUT_MS: f64 = 10_000.0;
pub(super) const AGENT_SPIN_LIMIT: u32 = 1_000;

#[derive(Clone, Copy)]
#[repr(u8)]
enum AgentMethod {
    Start,
    Broadcast,
    Report,
    GetReport,
    Leaving,
    ReceiveBroadcast,
    Sleep,
    TryYield,
    TrySleep,
    SetTimeout,
    MonotonicNow,
}

const AGENT_METHODS: &[(AgentMethod, Atom, f64)] = &[
    (AgentMethod::Start, crate::vm::static_atoms::static_atom!("start"), 1.0),
    (AgentMethod::Broadcast, crate::vm::static_atoms::static_atom!("broadcast"), 1.0),
    (AgentMethod::Report, crate::vm::static_atoms::static_atom!("report"), 1.0),
    (AgentMethod::GetReport, crate::vm::static_atoms::static_atom!("getReport"), 0.0),
    (AgentMethod::Leaving, crate::vm::static_atoms::static_atom!("leaving"), 0.0),
    (AgentMethod::ReceiveBroadcast, crate::vm::static_atoms::static_atom!("receiveBroadcast"), 1.0),
    (AgentMethod::Sleep, crate::vm::static_atoms::static_atom!("sleep"), 1.0),
    (AgentMethod::TryYield, crate::vm::static_atoms::static_atom!("tryYield"), 0.0),
    (AgentMethod::TrySleep, crate::vm::static_atoms::static_atom!("trySleep"), 1.0),
    (AgentMethod::SetTimeout, crate::vm::static_atoms::static_atom!("setTimeout"), 2.0),
    (AgentMethod::MonotonicNow, crate::vm::static_atoms::static_atom!("monotonicNow"), 0.0),
];

impl Vm {
    pub(super) fn install_host_agent(
        &mut self,
        p: &ResidualProgram,
        global: Value,
    ) -> Result<(), JsError> {
        let agent = self.object();
        for &(method, name, length) in AGENT_METHODS {
            let state = self.heap.alloc_array_of(self.proto.array, &[Value::number(method as u8 as f64)]);
            let function = self.named_native_in(Native::HostAgent, state, Some(self.realm.globals), name)?;
            self.define_native_length(function, length);
            self.set_builtin_value_named(agent, name, function)?;
        }
        let timeouts = self.object();
        for (name, timeout) in [
            (crate::vm::static_atoms::static_atom!("yield"), AGENT_YIELD_TIMEOUT_MS),
            (crate::vm::static_atoms::static_atom!("small"), AGENT_SMALL_TIMEOUT_MS),
            (crate::vm::static_atoms::static_atom!("long"), AGENT_LONG_TIMEOUT_MS),
            (crate::vm::static_atoms::static_atom!("huge"), AGENT_HUGE_TIMEOUT_MS),
        ] {
            self.set_named(p, timeouts, name, Value::number(timeout))?;
        }
        self.set_builtin_value_named(agent, crate::vm::static_atoms::static_atom!("timeouts"), timeouts)?;
        self.job.host_agent.installed = true;
        self.set_builtin_value_named(global, crate::vm::static_atoms::static_atom!("agent"), agent)
    }

    pub(super) fn call_host_agent(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let method = self.active_native_env().and_then(|env| {
            let elements = self.heap.array_elements(env)?;
            elements.first(self.heap.element_arena()).and_then(|value| value.as_number())
        });
        match method.and_then(AgentMethod::from_index) {
            Some(AgentMethod::Start) => self.agent_start(p, args),
            Some(AgentMethod::Broadcast) => self.agent_broadcast(p, args),
            Some(AgentMethod::Report) => self.agent_report(p, args),
            Some(AgentMethod::GetReport) => self.agent_get_report(p),
            Some(AgentMethod::Leaving) => Ok(Value::UNDEFINED),
            Some(AgentMethod::ReceiveBroadcast) => self.agent_receive_broadcast(p, args),
            Some(AgentMethod::Sleep | AgentMethod::TryYield | AgentMethod::TrySleep) => {
                self.agent_sleep(p, args)
            }
            Some(AgentMethod::SetTimeout) => self.agent_set_timeout(p, args),
            Some(AgentMethod::MonotonicNow) => Ok(Value::number(
                self.job.host_agent.started_at.elapsed().as_secs_f64() * AGENT_SLEEP_UNIT_MS,
            )),
            None => Err(JsError("invalid host agent method".into())),
        }
    }

    fn agent_start(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.heap.is_string(source) {
            return Err(self.expected_error(p, Expected::AgentStartExpectsAString));
        }
        self.begin_agent_callback();
        // The agent native's environment is its method-dispatch state, not a
        // realm global. Evaluate in the current agent realm instead of letting
        // evalScript's realm selection interpret that state as a global.
        let result = self.eval_script_native_in_realm(p, &[source]);
        self.end_agent_callback();
        result
    }

    fn agent_receive_broadcast(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.expected_error(p, Expected::AgentReceiveBroadcastExpectsACallback));
        }
        self.job.host_agent.callbacks.push(callback);
        Ok(Value::UNDEFINED)
    }

    fn agent_broadcast(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let buffer = args.first().copied().unwrap_or(Value::UNDEFINED);
        let callbacks = self.job.host_agent.callbacks.clone();
        for callback in callbacks {
            self.begin_agent_callback();
            let result = self.call_value(p, callback, Value::UNDEFINED, &[buffer]);
            self.end_agent_callback();
            result?;
        }
        Ok(Value::UNDEFINED)
    }

    fn agent_report(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let value = self.to_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let report = self.heap.alloc_string(value.clone().into());
        let index = self.job.host_agent.reports.len();
        self.job.host_agent.reports.push(report);
        self.job.host_agent.consumed_reports.grow(index + 1);
        let associates = matches!(value.as_str(), "ok" | "timed-out" | "not-equal")
            || [" ok", " timed-out", " not-equal"]
                .iter()
                .any(|suffix| value.ends_with(suffix));
        if let Some(waiter_id) = self.job.host_agent.current_waiter
            && let Some(waiter) = self
                .job
                .host_agent
                .waiters
                .iter_mut()
                .find(|waiter| waiter.id == waiter_id)
        {
            if associates && waiter.report.is_none() {
                waiter.report = Some(index);
            } else {
                waiter.followups.push(index);
            }
        }
        Ok(Value::UNDEFINED)
    }

    fn agent_get_report(&mut self, p: &ResidualProgram) -> Result<Value, JsError> {
        self.run_due_agent_timers(p);
        self.expire_agent_waiters(p)?;
        // The outer job pump owns Promise continuations. Draining here would
        // reenter the currently running getReport caller from the same queue.
        let now = crate::clock::host_instant();
        let report =
            self.job
                .host_agent
                .reports
                .iter()
                .enumerate()
                .find_map(|(index, report)| {
                    let consumed = self.job.host_agent.consumed_reports.contains(index);
                    let waiting = self.job.host_agent.waiters.iter().find(|waiter| {
                        waiter.report == Some(index) || waiter.followups.contains(&index)
                    });
                    (!consumed
                        && waiting.is_none_or(|waiter| {
                            waiter.woken || waiter.deadline.is_some_and(|deadline| deadline <= now)
                        }))
                    .then_some((index, *report))
                });
        let Some((index, report)) = report else {
            return Ok(Value::UNDEFINED);
        };
        self.job.host_agent.consumed_reports.insert(index);
        Ok(report)
    }

    fn agent_sleep(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let delay = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        if delay.is_finite() && delay > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(delay / AGENT_SLEEP_UNIT_MS));
        } else {
            std::thread::yield_now();
        }
        self.run_due_agent_timers(p);
        self.expire_agent_waiters(p)?;
        Ok(Value::UNDEFINED)
    }

    fn agent_set_timeout(&mut self, p: &ResidualProgram, args: &[Value]) -> Result<Value, JsError> {
        let callback = args.first().copied().unwrap_or(Value::UNDEFINED);
        if !self.is_function(callback) {
            return Err(self.expected_error(p, Expected::AgentSetTimeoutExpectsACallback));
        }
        let delay = self.to_number(p, args.get(1).copied().unwrap_or(Value::UNDEFINED))?;
        let delay = if delay.is_finite() && delay > 0.0 {
            delay
        } else {
            0.0
        };
        self.job.host_agent.timers.push(AgentTimer {
            callback,
            deadline: crate::clock::host_instant() + Duration::from_secs_f64(delay / AGENT_SLEEP_UNIT_MS),
        });
        Ok(Value::UNDEFINED)
    }

    fn run_due_agent_timers(&mut self, p: &ResidualProgram) {
        let now = crate::clock::host_instant();
        let (due, pending): (Vec<_>, Vec<_>) = self
            .job
            .host_agent
            .timers
            .drain(..)
            .partition(|timer| timer.deadline <= now);
        self.job.host_agent.timers = pending;
        for timer in due {
            self.begin_agent_callback();
            let _ = self.call_value(p, timer.callback, Value::UNDEFINED, &[]);
            self.end_agent_callback();
        }
    }

    fn expire_agent_waiters(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        let now = crate::clock::host_instant();
        let waiters = std::mem::take(&mut self.job.host_agent.waiters);
        let mut remaining = Vec::with_capacity(waiters.len());
        for waiter in waiters {
            if !waiter.deadline.is_some_and(|deadline| deadline <= now) {
                remaining.push(waiter);
                continue;
            }
            if let Some(promise) = waiter.async_promise {
                let timeout_result = self.heap.alloc_string("timed-out".into());
                self.promise_settle(p, promise, PromiseState::Fulfilled, timeout_result)?;
            } else if !waiter.woken {
                if let Some(report) = waiter.report {
                    self.replace_agent_report(report, "timed-out");
                }
                if let Some(timeout) = waiter.timeout_ms {
                    for report in waiter.followups {
                        if self.agent_report_is_number(report) {
                            self.replace_agent_report(report, &timeout.to_string());
                        }
                    }
                }
            }
        }
        self.job.host_agent.waiters = remaining;
        Ok(())
    }

    fn agent_report_is_number(&self, index: usize) -> bool {
        self.job
            .host_agent
            .reports
            .get(index)
            .is_some_and(|report| {
                self.heap
                    .string(*report)
                    .is_some_and(|value| value.host_string().parse::<f64>().is_ok())
            })
    }

    fn replace_agent_report(&mut self, index: usize, status: &str) {
        let Some(report) = self.job.host_agent.reports.get(index).copied() else {
            return;
        };
        let replacement = match self.heap.string(report) {
            Some(value) if value.host_string().contains(' ') => value
                .host_string()
                .rsplit_once(' ')
                .map(|(prefix, _)| format!("{prefix} {status}")),
            _ => Some(status.to_owned()),
        };
        if let Some(replacement) = replacement {
            self.job.host_agent.reports[index] = self.heap.alloc_string(replacement.into());
        }
    }

    fn begin_agent_callback(&mut self) {
        self.job.host_agent.active_callback = true;
        self.job.host_agent.spin_count = 0;
        self.job.host_agent.current_waiter = None;
    }

    fn end_agent_callback(&mut self) {
        self.job.host_agent.active_callback = false;
    }
}

impl AgentMethod {
    fn from_index(index: f64) -> Option<Self> {
        let index = index as u8;
        AGENT_METHODS
            .iter()
            .map(|&(method, _, _)| method)
            .find(|&method| method as u8 == index)
    }
}
