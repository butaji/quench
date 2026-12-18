use super::agent::{AGENT_SLEEP_UNIT_MS, AGENT_SPIN_LIMIT, AGENT_YIELD_TIMEOUT_MS};
use super::promise::PromiseState;
use super::*;
use crate::api::DescriptorFields;
use crate::bitset::BitSet;
use crate::staged::typed_elements::{
    NATIVE_LITTLE_ENDIAN, element_number, element_word, field_bits, store_field_bits,
};
use std::time::Instant;

/// The Atomics functions, each by the name it is installed under.
pub(crate) const ATOMICS_METHODS: &[(Atom, Native)] = &[
    (crate::vm::static_atoms::static_atom!("load"), Native::AtomicsLoad),
    (crate::vm::static_atoms::static_atom!("store"), Native::AtomicsStore),
    (crate::vm::static_atoms::static_atom!("add"), Native::AtomicsAdd),
    (crate::vm::static_atoms::static_atom!("sub"), Native::AtomicsSub),
    (crate::vm::static_atoms::static_atom!("and"), Native::AtomicsAnd),
    (crate::vm::static_atoms::static_atom!("or"), Native::AtomicsOr),
    (crate::vm::static_atoms::static_atom!("xor"), Native::AtomicsXor),
    (crate::vm::static_atoms::static_atom!("exchange"), Native::AtomicsExchange),
    (crate::vm::static_atoms::static_atom!("compareExchange"), Native::AtomicsCompareExchange),
    (crate::vm::static_atoms::static_atom!("isLockFree"), Native::AtomicsIsLockFree),
    (crate::vm::static_atoms::static_atom!("notify"), Native::AtomicsNotify),
    (crate::vm::static_atoms::static_atom!("wait"), Native::AtomicsWait),
    (crate::vm::static_atoms::static_atom!("waitAsync"), Native::AtomicsWaitAsync),
    (crate::vm::static_atoms::static_atom!("pause"), Native::AtomicsPause),
];

mod installation;
mod operands;
use operands::AtomicOperands;

mod atomic_validation;
mod atomic_values;
mod wait_notify;

pub struct HostAgentState {
    /// Whether `$262.agent` is installed. Its agents run cooperatively on this runtime's
    /// heap and thread, so this scheduler, not the shared backing, owns blocking.
    pub(super) installed: bool,
    pub(super) active_callback: bool,
    pub(super) spin_count: u32,
    pub(super) current_waiter: Option<usize>,
    pub(super) next_waiter: usize,
    pub(super) callbacks: Vec<Value>,
    pub(super) reports: Vec<Value>,
    pub(super) consumed_reports: BitSet,
    pub(super) waiters: Vec<AgentWaiter>,
    pub(super) timers: Vec<AgentTimer>,
    pub(super) started_at: Instant,
}

impl HostAgentState {
    /// Whether agents run inside this VM, sharing its heap and its emulated waiter list.
    pub(super) fn emulates_agents(&self) -> bool {
        self.active_callback || !self.callbacks.is_empty()
    }
}

pub(super) struct AgentWaiter {
    pub(super) id: usize,
    pub(super) buffer: Value,
    pub(super) index: usize,
    pub(super) report: Option<usize>,
    pub(super) followups: Vec<usize>,
    pub(super) deadline: Option<Instant>,
    pub(super) timeout_ms: Option<f64>,
    pub(super) woken: bool,
    pub(super) async_promise: Option<Value>,
}

pub(super) struct AgentTimer {
    pub(super) callback: Value,
    pub(super) deadline: Instant,
}

impl Default for HostAgentState {
    fn default() -> Self {
        Self {
            installed: false,
            active_callback: false,
            spin_count: 0,
            current_waiter: None,
            next_waiter: 0,
            callbacks: Vec::new(),
            reports: Vec::new(),
            consumed_reports: BitSet::default(),
            waiters: Vec::new(),
            timers: Vec::new(),
            started_at: crate::clock::host_instant(),
        }
    }
}

impl HostAgentState {
    pub(super) fn roots(&self) -> impl Iterator<Item = Value> + '_ {
        self.callbacks
            .iter()
            .copied()
            .chain(self.reports.iter().copied())
            .chain(
                self.waiters
                    .iter()
                    .flat_map(|waiter| std::iter::once(waiter.buffer).chain(waiter.async_promise)),
            )
            .chain(self.timers.iter().map(|timer| timer.callback))
    }
}

/// Whether an `Atomics` native waits on a shared location.
fn waits(native: Native) -> bool {
    matches!(native, Native::AtomicsWait | Native::AtomicsWaitAsync)
}

/// Whether an `Atomics` native waits on or notifies a shared location.
fn waits_or_notifies(native: Native) -> bool {
    waits(native) || native == Native::AtomicsNotify
}

impl Vm {
    /// Simulated Test262 agents can never be woken through the shared backing's waiter list
    /// or run while this thread blocks, so their scheduler serves every wait and notify. Once
    /// agents are started it also serves every access: they make progress only when an access
    /// yields to them.
    fn host_agent_owns_atomic(&self, native: Native) -> bool {
        self.job.host_agent.installed
            && (self.job.host_agent.emulates_agents() || waits_or_notifies(native))
    }

    fn atomic_shared_backing(
        &self,
        view: Value,
    ) -> Option<(
        std::sync::Arc<crate::shared_backing::SharedBacking>,
        usize,
        TypedArrayKind,
    )> {
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(view) else {
            return None;
        };
        let Some(Cell::ArrayBuffer { bytes, state, .. }) = self.heap.get(*buffer)
        else {
            return None;
        };
        if !state.shared() {
            return None;
        }
        Some((bytes.shared_backing()?, object.offset, object.native.kind()))
    }
    fn atomic_shared_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.atomic_array_kind(p, view)?;
        if waits_or_notifies(native) && !kind.is_waitable() {
            return Err(self.expected_error(p, Expected::AtomicsWaitNotifyRequiresIntArrayOrBigIntArray));
        }
        // ValidateAtomicAccess compares against the length read before ToIndex.
        let index = self.atomic_access_index(p, view, args.get(1).copied())?;
        let operands = self.atomic_operands(p, native, kind, args)?;
        let (backing, offset) = self.atomic_backing_offset(p, view, kind, index)?;
        if native == Native::AtomicsNotify {
            return self.atomic_notify(p, &backing, offset, operands.count);
        }
        if waits(native) {
            return self.atomic_wait_at(p, native, &backing, offset, kind, &operands);
        }
        let operation = self.atomic_rmw(p, native, operands.first)?;
        let operand = if native == Native::AtomicsCompareExchange {
            operands.replacement
        } else {
            operands.first
        };
        let old = self.atomic_access(p, &backing, offset, kind, operation, operand)?;
        if native == Native::AtomicsStore {
            return Ok(operands.stored.unwrap());
        }
        Ok(match kind {
            TypedArrayKind::BigInt64 => self.heap.alloc(Cell::bigint((old as i64).into())),
            TypedArrayKind::BigUint64 => self.heap.alloc(Cell::bigint(old.into())),
            _ => Value::number(element_bits_number(kind, old)),
        })
    }

    /// The element index `Atomics` reads from `index_arg`, validated against the length the array
    /// had before ToIndex ran (ValidateAtomicAccess compares against that length).
    fn atomic_access_index(
        &mut self,
        p: &ResidualProgram,
        view: Value,
        index_arg: Option<Value>,
    ) -> Result<usize, JsError> {
        let length = self.typed_array_length(view).unwrap_or(0);
        let index = self.atomic_index(p, index_arg)?;
        self.atomic_validate_index(p, length, index)?;
        Ok(index)
    }

    /// The shared backing of the typed array `view` and the byte offset of its element `index`.
    /// The array is validated again here, as converting the operands may have changed it.
    fn atomic_backing_offset(
        &mut self,
        p: &ResidualProgram,
        view: Value,
        kind: TypedArrayKind,
        index: usize,
    ) -> Result<(std::sync::Arc<crate::shared_backing::SharedBacking>, usize), JsError> {
        self.atomic_array_kind(p, view)?;
        self.atomic_validate_index(p, self.typed_array_length(view).unwrap_or(0), index)?;
        let (backing, base, _) = self
            .atomic_shared_backing(view)
            .ok_or_else(|| self.expected_error(p, Expected::SharedBackingDisappeared))?;
        let offset = base
            .checked_add(
                index
                    .checked_mul(kind.width())
                    .ok_or_else(|| self.range_error(p, "Atomic index overflow".into()))?,
            )
            .ok_or_else(|| self.range_error(p, "Atomic index overflow".into()))?;
        Ok((backing, offset))
    }

    /// `Atomics.wait` and `Atomics.waitAsync` on the element at `offset`.
    fn atomic_wait_at(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
        offset: usize,
        kind: TypedArrayKind,
        operands: &AtomicOperands,
    ) -> Result<Value, JsError> {
        if native == Native::AtomicsWaitAsync {
            return self.shared_wait_async(
                p,
                backing,
                offset,
                kind.width(),
                operands.first,
                operands.timeout,
            );
        }
        self.atomic_sync_wait(p, backing, offset, kind, operands)
    }

    /// `Atomics.wait` on the element at `offset`, blocking this thread until the wait ends.
    fn atomic_sync_wait(
        &mut self,
        p: &ResidualProgram,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
        offset: usize,
        kind: TypedArrayKind,
        operands: &AtomicOperands,
    ) -> Result<Value, JsError> {
        use crate::shared_backing::WaitResult;
        if !self.profile.can_block {
            return Err(self.expected_error(p, Expected::AtomicsWaitCannotBlockInThisAgent));
        }
        let result = backing
            .wait_with_interrupt(
                offset,
                kind.width(),
                operands.first,
                operands.timeout,
                &self.execution_interrupt_handle(),
            )
            .map_err(|_| self.expected_error(p, Expected::SharedWaitFailed))?;
        if result == WaitResult::Cancelled {
            self.check_execution_interrupt()?;
            return Err(JsError::validation(
                "Cancelled wait without interrupt".into(),
            ));
        }
        Ok(self.heap.alloc_string(wait_result_name(result).into()))
    }

    /// `Atomics.notify` on the element at `offset`: the number of waiters it woke.
    fn atomic_notify(
        &mut self,
        p: &ResidualProgram,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
        offset: usize,
        count: usize,
    ) -> Result<Value, JsError> {
        backing
            .notify(offset, count)
            .map(|n| Value::number(n as f64))
            .map_err(|_| self.expected_error(p, Expected::SharedNotifyFailed))
    }

    /// The old bits of the element at `offset` after a plain load, or a read-modify-write of
    /// `operand` by `operation`.
    fn atomic_access(
        &mut self,
        p: &ResidualProgram,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
        offset: usize,
        kind: TypedArrayKind,
        operation: Option<crate::shared_backing::Rmw>,
        operand: u64,
    ) -> Result<u64, JsError> {
        if let Some(op) = operation {
            backing.rmw(offset, kind.width(), operand, op)
        } else {
            backing.load(offset, kind.width())
        }
        .map_err(|_| self.expected_error(p, Expected::SharedAtomicAccessFailed))
    }

    /// The read-modify-write `native` performs on a shared element; `None` for a plain load.
    fn atomic_rmw(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        first: u64,
    ) -> Result<Option<crate::shared_backing::Rmw>, JsError> {
        use crate::shared_backing::Rmw;
        Ok(match native {
            Native::AtomicsLoad => None,
            Native::AtomicsStore | Native::AtomicsExchange => Some(Rmw::Exchange),
            Native::AtomicsAdd => Some(Rmw::Add),
            Native::AtomicsSub => Some(Rmw::Sub),
            Native::AtomicsAnd => Some(Rmw::And),
            Native::AtomicsOr => Some(Rmw::Or),
            Native::AtomicsXor => Some(Rmw::Xor),
            Native::AtomicsCompareExchange => Some(Rmw::CompareExchange(first)),
            _ => return Err(self.expected_error(p, Expected::UnsupportedSharedAtomicOperation)),
        })
    }
}

/// The name `Atomics.wait` returns for a wait's result.
fn wait_result_name(result: crate::shared_backing::WaitResult) -> &'static str {
    use crate::shared_backing::WaitResult;
    match result {
        WaitResult::Cancelled => unreachable!("checked above"),
        WaitResult::Ok => "ok",
        WaitResult::NotEqual => "not-equal",
        WaitResult::TimedOut => "timed-out",
    }
}

/// The Number of the integer element of `kind` whose bits are `bits` (its low `kind.width()`
/// bytes, as `field_bits` reads them): the element's load (`element_number`) of those bytes in
/// native order.
fn element_bits_number(kind: TypedArrayKind, bits: u64) -> f64 {
    let mut word = [0; std::mem::size_of::<u64>()];
    store_field_bits(&mut word[..kind.width()], bits, NATIVE_LITTLE_ENDIAN);
    element_number(kind, &word[..kind.width()], NATIVE_LITTLE_ENDIAN)
}

pub(super) struct SharedAsyncWaiter {
    pub(super) promise: Value,
    token: crate::shared_backing::AsyncWait,
}
impl Vm {
    fn shared_wait_async(
        &mut self,
        p: &ResidualProgram,
        backing: &std::sync::Arc<crate::shared_backing::SharedBacking>,
        offset: usize,
        width: usize,
        expected: u64,
        timeout: Option<std::time::Duration>,
    ) -> Result<Value, JsError> {
        use crate::shared_backing::{AsyncStart, WaitResult};
        let start = backing
            .wait_async(offset, width, expected, timeout)
            .map_err(|_| self.expected_error(p, Expected::SharedAsyncWaitFailed))?;
        let (is_async, value) = match start {
            AsyncStart::Ready(result) => (
                false,
                self.heap.alloc_string(
                    match result {
                        WaitResult::NotEqual => "not-equal",
                        _ => "timed-out",
                    }
                    .into(),
                ),
            ),
            AsyncStart::Pending(token) => {
                let promise = self.promise_object()?;
                self.job
                    .shared_async_waiters
                    .push(SharedAsyncWaiter { promise, token });
                (true, promise)
            }
        };
        self.async_wait_result(p, is_async, value)
    }

    /// The `{ async, value }` result `Atomics.waitAsync` returns.
    fn async_wait_result(
        &mut self,
        p: &ResidualProgram,
        is_async: bool,
        value: Value,
    ) -> Result<Value, JsError> {
        let value_root = self.heap.root(value);
        let result = self.object();
        let result_root = self.heap.root(result);
        let outcome = (|| {
            for (name, value) in [
                ("async", if is_async { Value::TRUE } else { Value::FALSE }),
                ("value", self.heap.root_value(value_root).unwrap()),
            ] {
                let key = self.heap.alloc_string(name.into());
                let target = self.heap.root_value(result_root).unwrap();
                if !self.define_own_property_record(
                    p,
                    target,
                    key,
                    DescriptorFields::<Value>::data(value),
                )? {
                    return Err(self.expected_error(p, Expected::CannotCreateAsyncWaitResult));
                }
            }
            Ok(self.heap.root_value(result_root).unwrap())
        })();
        self.heap.release_root(result_root);
        self.heap.release_root(value_root);
        outcome
    }
    pub(super) fn poll_shared_async_waiters(&mut self, p: &ResidualProgram) -> Result<(), JsError> {
        use crate::shared_backing::WaitResult;
        let waits = std::mem::take(&mut self.job.shared_async_waiters);
        let mut ready = Vec::new();
        for waiter in waits {
            if let Some(result) = waiter.token.poll() {
                let promise = self.heap.root(waiter.promise);
                ready.push((promise, result))
            } else {
                self.job.shared_async_waiters.push(waiter)
            }
        }
        let result = (|| {
            for (promise, result) in &ready {
                self.check_execution_interrupt()?;
                let text = match result {
                    WaitResult::Ok => "ok",
                    WaitResult::TimedOut => "timed-out",
                    WaitResult::NotEqual => "not-equal",
                    WaitResult::Cancelled => {
                        return Err(JsError::validation("Unexpected async cancellation".into()));
                    }
                };
                let value = self.heap.alloc_string(text.into());
                let promise = self.heap.root_value(*promise).unwrap();
                self.promise_settle(p, promise, PromiseState::Fulfilled, value)?
            }
            Ok(())
        })();
        for (promise, _) in ready {
            self.heap.release_root(promise);
        }
        result
    }
}
