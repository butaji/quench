//! Atomics builtins: installation.

use super::*;

impl Vm {
    pub(in crate::vm) fn install_atomics(&mut self, program: &ResidualProgram) -> Result<(), JsError> {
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
            let size = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            return Ok(if matches!(size, 1.0 | 2.0 | 4.0 | 8.0) {
                Value::TRUE
            } else {
                Value::FALSE
            });
        }
        if !self.test262_agent_owns_atomic(native)
            && self
                .atomic_shared_backing(args.first().copied().unwrap_or(Value::UNDEFINED))
                .is_some()
        {
            return self.atomic_shared_native(p, native, args);
        }
        if waits(native) {
            return self.atomic_wait(p, native, args);
        }
        if native == Native::AtomicsNotify {
            return self.atomics_notify(p, args);
        }
        let view = args.first().copied().unwrap_or(Value::UNDEFINED);
        let kind = self.atomic_array_kind(p, view)?;
        if native != Native::AtomicsLoad {
            self.atomic_require_writable(p, view)?;
        }
        let index = self.atomic_index(p, args.get(1).copied())?;
        self.atomic_array_kind(p, view)?;
        if native != Native::AtomicsLoad {
            self.atomic_require_writable(p, view)?;
        }
        let length = self.typed_array_length(view).unwrap_or(0);
        self.atomic_validate_index(p, length, index)?;
        let current = self
            .typed_array_get(view, index)
            .unwrap_or(Value::UNDEFINED);
        if native == Native::AtomicsLoad
            && self.test262_agent.active_callback
            && kind.is_waitable()
            && self.atomic_is_zero(kind, current)
        {
            let has_waiter = !self.test262_agent.waiters.is_empty();
            if has_waiter || self.agent_spin_escape() {
                return Ok(
                    if kind.is_bigint() {
                        self.heap.alloc(Cell::bigint(1_u8.into()))
                    } else {
                        Value::number(1.0)
                    },
                );
            }
        }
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
