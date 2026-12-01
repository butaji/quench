//! Vm dispatch: inline calls.

use super::*;

/// The list of `Reflect.apply(target, this, list)`, the window's third argument.
const REFLECT_APPLY_LIST_INDEX: usize = 2;

/// The argument list an inline apply pushes: borrowed where it already sits (a register window, or the caller's
/// kept `arguments`), or built for the call (a bound function's list, a dense array's values).
enum ApplyList {
    Borrowed(*const [Value]),
    Bound(smallvec::SmallVec<[Value; 8]>),
    Dense(Vec<Value>),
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
    /// Whether the dispatch loop may not push a call made by frame `f` as an activation of its
    /// own: an eval is in progress, `p` is a Wasm program (its calls keep Wasm's own activation
    /// and exhaustion accounting), `f` is not the top frame, `f` is the root activation, or the
    /// call is a strict terminal one that the host makes a proper tail call (`call_forms`).
    #[inline(always)]
    pub(super) fn inline_call_blocked(
        &self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
    ) -> bool {
        self.direct_eval
            || self.parameter_eval
            || p.kind == crate::bytecode::ProgramKind::Wasm
            || f + 1 != self.frames.len()
            || self.frames[f].function == super::super::ROOT_FUNCTION_ID
            || (self.host.proper_tail_calls()
                && i.returns_from_frame()
                && p.function(self.frames[f].function as usize).strict)
    }

    /// Whether the call at `pc` made by frame `f` is a JavaScript proper tail call: the host
    /// permits them, the call returns from its frame, and the call site permits it.
    #[inline(always)]
    pub(in crate::vm) fn js_tail_call_allowed(
        &self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> bool {
        self.host.proper_tail_calls()
            && i.returns_from_frame()
            && p.function(self.frames[f].function as usize)
                .permits_js_tail_call_at(pc.saturating_sub(1) as u32)
    }

    /// Starts a plain or array-spread call of an eligible same-realm user function as an
    /// activation of the running dispatch loop, or returns `None` to leave it to `step`. Such a
    /// call involves no direct eval (its callee is not the eval intrinsic) and neither eval mode
    /// is set before it, so the frame push leaves both untouched.
    #[inline(always)]
    pub fn try_inline_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        // A sloppy call that falls into a return of its result is pushed like any other; its
        // caller then returns the callee's completion (see `PendingGeneralCall::returns`).
        if !crate::staged::calls_ordinary(i.op())
            || i.direct_eval()
            || self.inline_call_blocked(p, f, i)
        {
            return None;
        }
        let callee = self.read(f, i.register_b());
        let Some(entry) = self.in_loop_call_entry(p, callee) else {
            return self.try_forwarded_user_call(p, f, i, pc, callee);
        };
        let target = (entry.program, entry.function, entry.env);
        if entry.push == super::super::InLoopPush::Settles {
            return self.try_settling_entry(p, f, i, pc, callee, target);
        }
        #[cfg(feature = "profile-lane-exits")]
        super::super::lane_exits::call_target(
            self.active_program.raw(),
            self.frames[f].function,
            pc as u32,
            callee,
            target.1,
        );
        self.profile.call_source(CallSource::Dynamic);
        // CallArray's input is an already materialized argument array. Copy its
        // indexed values before pushing the frame, just as `Vm::step` does. The
        // copied Values are rooted through activation setup below because the
        // caller resumes past the temporary array register before its frame is pushed.
        let array_arguments = match self.call_array_values(f, i) {
            Ok(arguments) => arguments,
            Err(error) => return Some(Err(error)),
        };
        // Collection happens only at back edges, tail calls and explicit host safepoints, none
        // of which can run while a frame is pushed; afterwards the new frame itself roots the
        // callee, receiver and arguments.
        self.push_in_loop_user_entry(p, f, i, pc, target, callee, array_arguments)
    }

    /// The frame push of an in-loop user call: the window's arguments, or the copied `CallArray` values, run the
    /// callee's compiled entry when it has one, else the frame is pushed (`push_user_call`).
    fn push_in_loop_user_entry(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        target: (ProgramId, u32, Value),
        callee: Value,
        array_arguments: Option<Vec<Value>>,
    ) -> Option<Result<StepResult, JsError>> {
        let window = i.call_window();
        let register_arguments: *const [Value] = self.register_window(f, window);
        // SAFETY: the window lies in the caller frame, which the tier's direct call only reads.
        let arguments: &[Value] = array_arguments
            .as_deref()
            .unwrap_or_else(|| unsafe { &*register_arguments });
        if let Some(value) =
            self.js_jit_compiled_call(p, (target.0, target.1), i.returns_from_frame(), arguments)
        {
            self.write(f, i.result_register(), value);
            return Some(Ok(StepResult::Continue));
        }
        let this = self.read(f, i.register_c());
        self.profile.call_target(1, arguments.len());
        self.push_user_call(
            p,
            f,
            pc,
            target,
            callee,
            this,
            arguments,
            i.result_register(),
            array_arguments.is_some(),
        )
    }

    /// The settling call of an in-loop entry: it consumes the ordinary register window, so a `CallArray` (whose
    /// materialized argument vector this continuation cannot take) is left to the original.
    fn try_settling_entry(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
        callee: Value,
        target: (ProgramId, u32, Value),
    ) -> Option<Result<StepResult, JsError>> {
        if crate::staged::calls_array(i.op()) {
            return None;
        }
        self.try_settling_call(p, f, i, pc, callee, target)
    }

    /// The values of the argument array a `CallArray` names, copied before its frame is pushed (`None` for any
    /// other call).
    fn call_array_values(
        &self,
        f: usize,
        i: WideInstruction,
    ) -> Result<Option<Vec<Value>>, JsError> {
        if !crate::staged::calls_array(i.op()) {
            return Ok(None);
        }
        Ok(Some(self.array_values(self.read(f, i.call_window().base))?))
    }

    /// `push_in_loop_call` of `target` for `callee` with receiver `this` and `arguments`. A copied array's
    /// values (`rooted`) are rooted through the callee's setup, since the caller resumes past the array's register.
    fn push_user_call(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        target: (ProgramId, u32, Value),
        callee: Value,
        this: Value,
        arguments: &[Value],
        destination: crate::bytecode::Register,
        rooted: bool,
    ) -> Option<Result<StepResult, JsError>> {
        if !rooted {
            return self.push_in_loop_call(p, f, pc, target, callee, this, arguments, destination);
        }
        // SAFETY: see `push_general_user_frame`; the window outlives callee setup.
        let roots = std::iter::once(callee)
            .chain(std::iter::once(this))
            .chain(arguments.iter().copied());
        self.with_call_roots(roots, |vm| {
            vm.push_in_loop_call(p, f, pc, target, callee, this, arguments, destination)
        })
    }

    /// A plain construction the loop pushes in place (`inline_construct_target`), its receiver bound.
    pub(in crate::vm) fn try_inline_construct(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        if i.is_super_construct() {
            return self.try_inline_super_construct(p, f, i, pc);
        }
        let crate::bytecode::ConstructArguments::Registers(window) = i.construct_arguments() else {
            return None;
        };
        let callee = self.read(f, i.register_b());
        let arguments: *const [Value] = self.register_window(f, window);
        if let Some((program, id, env, this)) = self.inline_construct_target(p, f, callee) {
            // SAFETY: see `push_general_user_frame`; the window outlives callee setup.
            return self.push_in_loop_activation(
                p,
                f,
                pc,
                (program, id, env),
                callee,
                this,
                unsafe { &*arguments },
                i.result_register(),
                CallCompletion::Constructor(this),
            );
        }
        // A derived class constructor: its frame binds `this` at `super(...)`, and its pending
        // call applies the derived return rules, as `construct_value` would around a nested run.
        let (program, id, env) = self.inline_derived_construct_target(p, f, callee)?;
        // SAFETY: as above.
        self.push_in_loop_activation(
            p,
            f,
            pc,
            (program, id, env),
            callee,
            Value::UNDEFINED,
            unsafe { &*arguments },
            i.result_register(),
            CallCompletion::DerivedConstructor,
        )
    }

    /// `super(...)` of the running constructor pushed in place (`inline_super_construct_target`):
    /// the parent's [[Construct]] with the constructor's `new.target`, a base parent's over the
    /// receiver made from it (`CallCompletion::Constructor`), a derived parent's binding its own
    /// (`CallCompletion::DerivedConstructor`). The construction's value lands in the record's
    /// register, which `SuperCallCheck` and `InitializeThis` then bind, as after
    /// `construct_super_value`. Applied arguments (an implicit constructor's rest list) are
    /// passed where a dense array holds them (`dense_super_arguments`); arguments that reading
    /// would run guest code for, and any other parent, keep that path.
    pub(super) fn try_inline_super_construct(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        i: WideInstruction,
        pc: usize,
    ) -> Option<Result<StepResult, JsError>> {
        let parent = self.read(f, i.register_b());
        let construction = self.inline_super_construct_target(p, f, parent)?;
        let listed;
        let arguments: *const [Value] = match i.construct_arguments() {
            crate::bytecode::ConstructArguments::Registers(window) => {
                std::ptr::from_ref(self.register_window(f, window))
            }
            crate::bytecode::ConstructArguments::Array(register) => {
                listed = self.dense_super_arguments(self.read(f, register))?;
                std::ptr::from_ref(listed.as_slice())
            }
        };
        // SAFETY: see `push_general_user_frame`; the window (or list) outlives callee setup.
        self.push_in_loop_construction(
            p,
            f,
            pc,
            construction.target,
            (parent, Some(construction.new_target)),
            construction.this,
            unsafe { &*arguments },
            i.result_register(),
            construction.completion,
        )
    }

    /// A field read's `getter`, a user function the loop may push in place, run as the next
    /// in-loop activation with receiver `this` and no arguments, writing `destination`.
    #[inline(never)]
    pub(in crate::vm) fn try_inline_getter(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        pc: usize,
        getter: Value,
        this: Value,
        destination: crate::bytecode::Register,
    ) -> Option<Result<StepResult, JsError>> {
        if self.direct_eval
            || self.parameter_eval
            || p.kind == crate::bytecode::ProgramKind::Wasm
            || f + 1 != self.frames.len()
            || self.frames[f].function == super::super::ROOT_FUNCTION_ID
        {
            return None;
        }
        let target = self.in_loop_call_target(p, getter)?;
        self.push_in_loop_call(p, f, pc, target, getter, this, &[], destination)
    }

    /// The program, function and environment of `callee` when it is a user function of a
    /// JavaScript program in the current realm that the loop may push in place: a non-root
    /// ordinary body (`CallPlan::in_loop`). Resolved targets are cached (`InLoopCallTarget`).
    #[inline(always)]
    pub fn in_loop_call_target(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value)> {
        self.in_loop_call_entry(p, callee)
            .filter(|target| target.push == super::super::InLoopPush::Body)
            .map(|target| (target.program, target.function, target.env))
    }

    /// The program, function and environment of `callee` when the loop pushes it as a settling
    /// call (`InLoopPush::Settles`): an async body, which the lane starts as a job
    /// (`Vm::start_async_call`).
    pub fn in_loop_settling_target(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<(ProgramId, u32, Value)> {
        self.in_loop_call_entry(p, callee)
            .filter(|target| target.push == super::super::InLoopPush::Settles)
            .map(|target| (target.program, target.function, target.env))
    }

    /// The cached target of `callee` for `new` as well as for a call (`InLoopCallTarget`): the
    /// entry of `callee`'s slot, resolved and cached on a miss. Its `push` may be
    /// `InLoopPush::Unpushed`, and its `construct` classifies a construction.
    #[inline(always)]
    pub(in crate::vm) fn in_loop_entry(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<super::super::InLoopCallTarget> {
        let heap_index = callee.heap_index()?;
        let index = heap_index as usize & (super::super::CALL_TARGET_CACHE_SIZE - 1);
        let cached = self.call_targets[index];
        if cached.callee == callee {
            return Some(cached);
        }
        self.resolve_in_loop_call_target(p, callee, index)
    }

    /// The cached in-loop push of `callee`, of either kind (`InLoopPush`).
    #[inline(always)]
    pub(super) fn in_loop_call_entry(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
    ) -> Option<super::super::InLoopCallTarget> {
        let Some(heap_index) = callee.heap_index() else {
            #[cfg(feature = "profile-lane-exits")]
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::NonHeapCallee,
            );
            return None;
        };
        let index = heap_index as usize & (super::super::CALL_TARGET_CACHE_SIZE - 1);
        let cached = self.call_targets[index];
        if cached.callee == callee && cached.push != super::super::InLoopPush::Unpushed {
            #[cfg(feature = "profile-lane-exits")]
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::PositiveCacheHit,
            );
            return Some(cached);
        }
        let target = self
            .resolve_in_loop_call_target(p, callee, index)
            .filter(|target| target.push != super::super::InLoopPush::Unpushed);
        #[cfg(feature = "profile-lane-exits")]
        if target.is_some() {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::PositiveResolution,
            );
        } else {
            self.record_call_eligibility_miss(p, callee);
        }
        target
    }

    #[cfg(feature = "profile-lane-exits")]
    pub(super) fn record_call_eligibility_miss(&self, p: &ResidualProgram, callee: Value) {
        let Some(record) = self.heap.function(callee) else {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::NativeOrWrongRealmOrNonCallable,
            );
            return;
        };
        let FunctionKind::User(program, function) = &record.kind else {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::NativeOrWrongRealmOrNonCallable,
            );
            return;
        };
        if self.record_realm(record) != self.realm.globals {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::NativeOrWrongRealmOrNonCallable,
            );
            return;
        }
        let Some(owner) = (if *program == self.active_program {
            Some(p)
        } else {
            self.programs.residual(*program)
        }) else {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::MissingProgramOrFunction,
            );
            return;
        };
        let unsupported = owner.function_get(*function as usize).is_none_or(|body| {
            let plan = body.call_plan(owner);
            !plan.in_loop && !plan.settles_in_loop
        });
        if *function == super::super::ROOT_FUNCTION_ID
            || owner.kind == crate::bytecode::ProgramKind::Wasm
            || unsupported
        {
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::UnsupportedCallPlan,
            );
        } else {
            // Keep this bucket conservative if a new resolver rejection is added.
            super::super::lane_exits::call_eligibility(
                super::super::lane_exits::CallEligibility::MissingProgramOrFunction,
            );
        }
    }

    #[inline(never)]
    pub(super) fn resolve_in_loop_call_target(
        &mut self,
        p: &ResidualProgram,
        callee: Value,
        index: usize,
    ) -> Option<super::super::InLoopCallTarget> {
        let (program, function, env) = self.same_realm_user_target(callee)?;
        let owner = if program == self.active_program {
            p
        } else {
            self.programs.residual(program)?
        };
        if function == super::super::ROOT_FUNCTION_ID
            || owner.kind == crate::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        let body = owner.function_get(function as usize)?;
        let plan = body.call_plan(owner);
        let push = if plan.in_loop {
            super::super::InLoopPush::Body
        } else if plan.settles_in_loop || suspends_in_loop(body) {
            super::super::InLoopPush::Settles
        } else {
            super::super::InLoopPush::Unpushed
        };
        let construct = self.in_loop_construct_kind(callee, body);
        let target = super::super::InLoopCallTarget {
            callee,
            program,
            function,
            env,
            push,
            construct,
        };
        // A callee that neither a call nor a construction may push is not cached, so plain calls
        // of it leave the slots they had.
        if push != super::super::InLoopPush::Unpushed
            || construct != super::super::ConstructKind::No
        {
            self.call_targets[index] = target;
        }
        Some(target)
    }

    /// The construction class of `callee`, whose body is `body`. A call-only closure (`Value::known_closure`)
    /// has no heap record and is never constructed.
    fn in_loop_construct_kind(
        &self,
        callee: Value,
        body: &crate::bytecode::Function,
    ) -> super::super::ConstructKind {
        if self.heap.function(callee).is_some() {
            Self::construct_kind(body)
        } else {
            super::super::ConstructKind::No
        }
    }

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
        let mut target = self.read(f, i.register_c());
        let window: *const [Value] = self.register_window(f, i.call_window());
        // SAFETY: see `push_general_user_frame`; the window outlives callee setup.
        let window = unsafe { &*window };
        let mut this = window.first().copied().unwrap_or(Value::UNDEFINED);
        // `f.call(...)`, a bound function without bound arguments, or an uncurried builtin
        // (`Vm::forwarded_call`). A forwarded `arguments` reaches here unmaterialized, which
        // only `apply` takes as its list.
        let forwarded = if crate::staged::calls(i.op()) {
            self.forwarded_call(callee, target, window)
        } else {
            None
        };
        let list = match forwarded {
            Some(super::super::function::Forwarded {
                callee: forwarded_target,
                receiver: forwarded_this,
                args: forwarded_arguments,
                ..
            }) => {
                (target, this) = (forwarded_target, forwarded_this);
                ApplyList::Borrowed(std::ptr::from_ref(forwarded_arguments))
            }
            None => {
                let (native_target, native_this, list) =
                    self.native_apply_target(f, i, callee, target, this, window)?;
                (target, this) = (native_target, native_this);
                list
            }
        };
        let arguments = list.as_slice();
        let resolved = self.in_loop_call_target(p, target)?;
        self.profile.call_source(CallSource::Dynamic);
        self.profile.call_target(1, arguments.len());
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
        match self.heap.function(callee) {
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
            }) => match window.get(1).copied().unwrap_or(Value::UNDEFINED) {
                // The caller's unmaterialized `arguments`: the values its frame kept.
                Value::UNMATERIALIZED_ARGUMENTS => {
                    let kept: *const [Value] = self.frames[f].original_arguments.as_slice();
                    Some((target, this, ApplyList::Borrowed(kept)))
                }
                list => Some((
                    target,
                    this,
                    ApplyList::Dense(self.dense_apply_arguments(list)?),
                )),
            },
            _ => None,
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
        let list = ApplyList::Bound(super::super::function::bound_then(&bound, window));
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
        if !crate::staged::calls(i.op()) || self.heap.array(list).is_none() {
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
                self.heap.function(callee),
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
