//! Vm dispatch: inline applies (`f.call`, `f.apply`, `Reflect.apply`, bound calls) and their targets.

use super::*;
use crate::vm::dispatch::ApplyValues;

/// The list of `Reflect.apply(target, this, list)`, the window's third argument.
const REFLECT_APPLY_LIST_INDEX: usize = 2;

/// The argument list an inline apply pushes: borrowed where it already sits (a register window, or the caller's
/// kept `arguments`), or built for the call (a bound function's list, a dense array's values).
enum ApplyList {
    Borrowed(*const [Value]),
    Bound(ApplyValues),
    Dense(ApplyValues),
}

impl ApplyList {
    fn as_slice(&self) -> &[Value] {
        match self {
            // SAFETY: a borrowed window or kept list lies in a frame the push leaves in place until callee setup ends.
            Self::Borrowed(list) => unsafe { &**list },
            Self::Bound(list) => list.as_slice(),
            Self::Dense(list) => list.as_slice(),
        }
    }
}

impl Vm {
    /// `f.call(this, ...args)`, `f.apply(this, list)` and `Reflect.apply(f, this, list)` of
    /// the intrinsic natives, and a call of `f.bind(this, ...bound)`, invoke `f` with no
    /// observable step of their own when `list` is a dense array, so when
    /// `try_inline_user_call` declines a call whose callee is one of them and `f` is a user
    /// function the loop may push (`in_loop_call_target`), `f` is pushed directly, in its own
    /// program. It applies `try_inline_user_call`'s conditions to the call; it stays out of
    /// line so ordinary user calls keep their code.
    #[inline(never)]
    pub(in crate::vm) fn try_inline_call_apply(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        if !crate::staged::calls_positional(i.op()) || self.inline_call_blocked(p, f, i) {
            return None;
        }
        let callee = self.read(f, i.register_b());
        let target = self.read(f, i.register_c());
        let window: *const [Value] = self.register_window(f, i.call_window());
        // SAFETY: see `push_general_user_frame`; the window outlives callee setup.
        let window = unsafe { &*window };
        let this = window.first().copied().unwrap_or(Value::UNDEFINED);
        let (target, this, list) = self.apply_call_parts(f, i, callee, target, this, window)?;
        let arguments = list.as_slice();
        let resolved = self.in_loop_call_target(p, target)?;
        self.core.profile.call_source(CallSource::Dynamic);
        self.core.profile.call_target(1, arguments.len());
        self.push_in_loop_call(
            p,
            f,
            pc,
            resolved,
            target,
            this,
            arguments,
            i.result_register(),
        )
    }

    /// The callee, receiver and argument list an inline apply pushes: a forwarded call (`f.call`, a bound function
    /// without bound arguments, an uncurried builtin, `Vm::forwarded_call`), else the native's own
    /// (`native_apply_target`). A forwarded `arguments` reaches here unmaterialized, which only `apply` takes as its
    /// list.
    fn apply_call_parts(
        &self,
        f: usize,
        i: WideInstruction,
        callee: Value,
        target: Value,
        this: Value,
        window: &[Value],
    ) -> Option<(Value, Value, ApplyList)> {
        let forwarded = if crate::staged::calls(i.op()) {
            self.forwarded_call(callee, target, window)
        } else {
            None
        };
        match forwarded {
            Some(super::super::super::function::Forwarded {
                callee: forwarded_target,
                receiver: forwarded_this,
                args: forwarded_arguments,
                ..
            }) => Some((
                forwarded_target,
                forwarded_this,
                ApplyList::Borrowed(std::ptr::from_ref(forwarded_arguments)),
            )),
            None => self.native_apply_target(f, i, callee, target, this, window),
        }
    }

    /// The target, receiver and argument list of an inline apply whose callee is a native that takes them: a bound
    /// function without bound arguments, `Reflect.apply`, or `Function.prototype.apply`. `None` leaves the call to
    /// the original.
    fn native_apply_target(
        &self,
        f: usize,
        i: WideInstruction,
        callee: Value,
        target: Value,
        this: Value,
        window: &[Value],
    ) -> Option<(Value, Value, ApplyList)> {
        match self.core.heap.function(callee) {
            // A bound function calls its target with its bound `this`, its bound arguments
            // and then the call's, and takes no observable step of its own.
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::FunctionBoundCall),
                env,
                ..
            }) => self.bound_apply_target(i, *env, window),
            // `Reflect.apply` takes its target and receiver as arguments and requires a list
            // object, which only a dense array answers here.
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::ReflectApply),
                ..
            }) => self.reflect_apply_target(i, window),
            Some(FunctionRecord {
                kind: FunctionKind::Native(Native::FunctionApply),
                ..
            }) => self.function_apply_target(f, target, this, window),
            _ => None,
        }
    }

    /// The target, receiver and list of an inline `Function.prototype.apply`: the caller's kept `arguments` when the
    /// list is unmaterialized, else a dense array's values.
    fn function_apply_target(
        &self,
        f: usize,
        target: Value,
        this: Value,
        window: &[Value],
    ) -> Option<(Value, Value, ApplyList)> {
        match window.get(1).copied().unwrap_or(Value::UNDEFINED) {
            // The caller's unmaterialized `arguments`: the values its frame kept.
            Value::UNMATERIALIZED_ARGUMENTS => {
                let kept: *const [Value] = self.call_stack.frames[f].original_arguments.as_slice();
                Some((target, this, ApplyList::Borrowed(kept)))
            }
            list => Some((
                target,
                this,
                ApplyList::Dense(self.dense_apply_arguments(list)?),
            )),
        }
    }

    /// The target, receiver and list of an inline apply of a bound function: its bound arguments, then the
    /// call's. `None` leaves the call to the original.
    fn bound_apply_target(
        &self,
        i: WideInstruction,
        env: Value,
        window: &[Value],
    ) -> Option<(Value, Value, ApplyList)> {
        // A forwarded `arguments` reaches here unmaterialized, which only `apply`
        // takes as its list.
        if !crate::staged::calls(i.op()) {
            return None;
        }
        let (bound_target, bound_this, bound) = self.bound_function_parts(env)?;
        let list = ApplyList::Bound(super::super::super::function::bound_then(&bound, window));
        Some((bound_target, bound_this, list))
    }

    /// The target, receiver and list of an inline `Reflect.apply`: the list must be a dense array.
    fn reflect_apply_target(
        &self,
        i: WideInstruction,
        window: &[Value],
    ) -> Option<(Value, Value, ApplyList)> {
        let list = window
            .get(REFLECT_APPLY_LIST_INDEX)
            .copied()
            .unwrap_or(Value::UNDEFINED);
        if !crate::staged::calls(i.op()) || self.core.heap.array(list).is_none() {
            return None;
        }
        let apply_arguments = self.dense_apply_arguments(list)?;
        let target = window.first().copied().unwrap_or(Value::UNDEFINED);
        let this = window.get(1).copied().unwrap_or(Value::UNDEFINED);
        Some((target, this, ApplyList::Dense(apply_arguments)))
    }

    /// `Reflect.apply(f, this, list)` of the intrinsic native, tried before the plain user
    /// call: `try_inline_call_apply` pushes `f` in place when `list` is a dense array.
    #[inline(never)]
    pub(in crate::vm) fn try_inline_reflect_apply(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        let callee = self.read(f, i.register_b());
        if !crate::staged::calls(i.op())
            || !matches!(
                self.core.heap.function(callee),
                Some(FunctionRecord {
                    kind: FunctionKind::Native(Native::ReflectApply),
                    ..
                })
            )
        {
            return None;
        }
        self.try_inline_call_apply(p, f, i, pc)
    }
}
