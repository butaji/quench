//! Atomics builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_atomics(
        &mut self,
        program: &ResidualProgram,
    ) -> Result<(), JsError> {
        let atomics = self.object();
        for (name, native) in [
            ("load", Native::AtomicsLoad),
            ("store", Native::AtomicsStore),
            ("add", Native::AtomicsAdd),
            ("sub", Native::AtomicsSub),
            ("and", Native::AtomicsAnd),
            ("or", Native::AtomicsOr),
            ("xor", Native::AtomicsXor),
            ("exchange", Native::AtomicsExchange),
            ("compareExchange", Native::AtomicsCompareExchange),
            ("isLockFree", Native::AtomicsIsLockFree),
            ("notify", Native::AtomicsNotify),
            ("wait", Native::AtomicsWait),
            ("waitAsync", Native::AtomicsWaitAsync),
            ("pause", Native::AtomicsPause),
        ] {
            self.set_builtin_named(program, atomics, name, native)?;
        }
        self.install_builtin_to_string_tag(atomics, "Atomics")?;
        self.global(program, "Atomics", atomics)
    }

    /// Whether an access runs on the shared backing of its array rather than on the heap.
    fn atomic_uses_shared_backing(&self, native: Native, args: &[Value]) -> bool {
        !self.test262_agent_owns_atomic(native)
            && self
                .atomic_shared_backing(args.first().copied().unwrap_or(Value::UNDEFINED))
                .is_some()
    }

    /// `Atomics.isLockFree`: whether an element of `size` bytes is lock-free.
    fn atomics_is_lock_free(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let size = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        Ok(if matches!(size, 1.0 | 2.0 | 4.0 | 8.0) {
            Value::TRUE
        } else {
            Value::FALSE
        })
    }

    /// The element kind and index an access of `native` to `view` at `index_arg` reads, after
    /// the checks that apply to it: the array must be writable for every operation but a load.
    fn atomic_element_access(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        view: Value,
        index_arg: Option<Value>,
    ) -> Result<(TypedArrayKind, usize), JsError> {
        let kind = self.atomic_array_kind(p, view)?;
        if native != Native::AtomicsLoad {
            self.atomic_require_writable(p, view)?;
        }
        let index = self.atomic_index(p, index_arg)?;
        self.atomic_array_kind(p, view)?;
        if native != Native::AtomicsLoad {
            self.atomic_require_writable(p, view)?;
        }
        let length = self.typed_array_length(view).unwrap_or(0);
        self.atomic_validate_index(p, length, index)?;
        Ok((kind, index))
    }

    /// Whether an `Atomics.load` of the zero `current` in a waitable element of an agent's
    /// callback reads 1 instead: while another agent waits, or when the spin escape allows it.
    fn atomic_load_escapes(
        &mut self,
        native: Native,
        kind: TypedArrayKind,
        current: Value,
    ) -> bool {
        native == Native::AtomicsLoad
            && self.core.test262_agent.active_callback
            && kind.is_waitable()
            && self.atomic_is_zero(kind, current)
            && (!self.core.test262_agent.waiters.is_empty() || self.agent_spin_escape())
    }

    pub(in crate::vm) fn atomics_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::AtomicsPause {
            return Ok(Value::UNDEFINED);
        }
        if native == Native::AtomicsIsLockFree {
            return self.atomics_is_lock_free(p, args);
        }
        if self.atomic_uses_shared_backing(native, args) {
            return self.atomic_shared_native(p, native, args);
        }
        if waits(native) {
            return self.atomic_wait(p, native, args);
        }
        if native == Native::AtomicsNotify {
            return self.atomics_notify(p, args);
        }
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let (kind, index) = self.atomic_element_access(p, native, view, args.get(1).copied())?;
        let current = self
            .typed_array_get(view, index)
            .unwrap_or(Value::UNDEFINED);
        if self.atomic_load_escapes(native, kind, current) {
            return Ok(if kind.is_bigint() {
                self.core.heap.alloc(Cell::bigint(1_u8.into()))
            } else {
                Value::number(1.0)
            });
        }
        self.atomic_element_operation(p, native, kind, view, index, current, args)
    }

    /// The result of an `Atomics` operation on the element `current` at `index` of `view`.
    fn atomic_element_operation(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        kind: TypedArrayKind,
        view: Value,
        index: usize,
        current: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        match native {
            Native::AtomicsLoad => Ok(current),
            Native::AtomicsStore
            | Native::AtomicsAdd
            | Native::AtomicsSub
            | Native::AtomicsAnd
            | Native::AtomicsOr
            | Native::AtomicsXor
            | Native::AtomicsExchange
            | Native::AtomicsCompareExchange => {
                if kind.is_bigint() {
                    self.atomic_bigint(p, native, view, index, current, args)
                } else {
                    self.atomic_number(p, native, kind, view, index, current, args)
                }
            }
            _ => unreachable!(),
        }
    }
}
